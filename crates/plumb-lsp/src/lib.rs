//! The language server for mod sources ([vscode-design.md](../../../docs/vscode-design.md#language-server)):
//! a source tree's problems as `plumb check` reports them, formatting as `plumb fmt` does, and
//! hover and go to definition for the names of `.sima` files. The library's `.sima` files get
//! their problems as the daemon resolves them, hover and go to definition for what they
//! declare, and formatting of their layout.
//!
//! [`serve`] runs one session over any byte stream speaking LSP's framing; the daemon serves it
//! on `/lsp`, and `plumb lsp` connects an editor's stdio to that.

mod analysis;
mod library;
mod text;

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use plumb_core::Package;
use plumb_source::{MANIFEST, PackageSymbols};
use sima::library::{self as lib, Declarations, Library};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;
use tower_lsp_server::jsonrpc::Result;
use tower_lsp_server::ls_types::*;
use tower_lsp_server::{Client, LanguageServer, LspService, Server};

pub use analysis::{Analysis, Problem, Resolved, analyse};

/// The game's objects.package and the names it gives, read once and kept for the life of the
/// process, so every session and every analysis shares them.
pub struct Game {
    pub package: &'static Package,
    pub symbols: PackageSymbols<'static>,
}

impl Game {
    /// Keeps `package` and its names for the rest of the process.
    pub fn leak(package: Package) -> &'static Game {
        let package: &'static Package = Box::leak(Box::new(package));
        Box::leak(Box::new(Game {
            package,
            symbols: PackageSymbols::new(package),
        }))
    }
}

/// What a session reads besides the files: the daemon's game and library.
pub trait Host: Send + Sync + 'static {
    /// The game's objects.package and its names, for trees whose manifest needs the game's names.
    fn game(&self) -> Option<&'static Game>;
    /// The library's declarations, which hovers show and definitions go to.
    fn declarations(&self) -> Option<Arc<Declarations>>;
    /// The library folders, the first winning.
    fn library_folders(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    /// A library's declarations with every problem, as the daemon resolves them.
    fn resolve_library(&self, library: &Library) -> (Declarations, Vec<lib::Problem>) {
        let d = library.resolve(&|_| None);
        let problems = library.problems().chain(&d.problems).cloned().collect();
        (d, problems)
    }
}

/// Serves one LSP session over `read` and `write` until the client exits.
pub async fn serve(read: impl AsyncRead + Unpin, write: impl AsyncWrite, host: Arc<dyn Host>) {
    let (service, socket) = LspService::new(|client| Backend {
        client,
        host,
        state: Arc::new(Mutex::new(State::default())),
    });
    Server::new(read, write, socket).serve(service).await;
}

/// How long a change waits for the next before the tree is read again.
const SETTLE: Duration = Duration::from_millis(250);

struct Backend {
    client: Client,
    host: Arc<dyn Host>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    /// Open documents by path.
    open: HashMap<PathBuf, String>,
    /// Per tree root: how many changes it has seen, and its analysis as of one of them.
    trees: HashMap<PathBuf, Tree>,
    library: Lib,
}

#[derive(Default)]
struct Lib {
    changes: u64,
    analysis: Option<(u64, Arc<library::LibraryAnalysis>)>,
    published: BTreeSet<PathBuf>,
}

#[derive(Default)]
struct Tree {
    changes: u64,
    analysis: Option<(u64, Arc<Analysis>)>,
    /// The analysis being made, as of a change; requests for that change wait for it.
    running: Option<(u64, watch::Receiver<Option<Arc<Analysis>>>)>,
    /// Recent analyses by the content they read, newest last, so text read before is not
    /// built again.
    by_content: VecDeque<(u64, Arc<Analysis>)>,
    /// The files diagnostics were published for, to clear when they have none.
    published: BTreeSet<String>,
}

/// How many analyses a tree keeps by content.
const BY_CONTENT: usize = 4;

/// A hash of what an analysis reads: the tree's files and the library's declarations.
fn content_hash(tree: &plumb_source::SourceTree, declarations: Option<&Arc<Declarations>>) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    tree.files.hash(&mut h);
    declarations.map(Arc::as_ptr).hash(&mut h);
    h.finish()
}

fn lock(m: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The source tree a file is in: the nearest folder above it with a manifest.
fn root_of(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .skip(1)
        .find(|d| d.join(MANIFEST).is_file())
        .map(Path::to_path_buf)
}

/// A path's place in its tree, `/`-separated.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    Some(
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

fn path_of(uri: &Uri) -> Option<PathBuf> {
    uri.to_file_path().map(|p| p.into_owned())
}

impl Backend {
    /// Whether `path` is one of the library's files.
    fn in_library(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "sima")
            && self.host.library_folders().iter().any(|f| library::is_under(path, f))
    }

    /// The library's analysis as of its latest change.
    async fn library(&self) -> Option<Arc<library::LibraryAnalysis>> {
        let (changes, open) = {
            let state = lock(&self.state);
            if let Some((at, a)) = &state.library.analysis
                && *at == state.library.changes
            {
                return Some(a.clone());
            }
            (state.library.changes, state.open.clone())
        };
        let host = self.host.clone();
        let analysis =
            tokio::task::spawn_blocking(move || Arc::new(library::analyse(&host.library_folders(), &open, &*host)))
                .await
                .ok()?;
        let mut state = lock(&self.state);
        if state.library.changes == changes {
            state.library.analysis = Some((changes, analysis.clone()));
        }
        Some(analysis)
    }

    /// Notes a change to a library file, and publishes the library's problems once changes
    /// settle.
    fn library_changed(&self) {
        let changes = {
            let mut state = lock(&self.state);
            state.library.changes += 1;
            state.library.changes
        };
        let this = self.clone_handle();
        tokio::spawn(async move {
            tokio::time::sleep(SETTLE).await;
            if lock(&this.state).library.changes == changes {
                this.publish_library().await;
            }
        });
    }

    /// The URI of `path` as the client wrote it when it has the file open.
    fn uri_of(&self, path: &Path) -> Option<Uri> {
        let state = lock(&self.state);
        let open = state.open.keys().find(|p| library::same_path(p, path));
        Uri::from_file_path(open.map_or(path, PathBuf::as_path))
    }

    async fn publish_library(&self) {
        let Some(analysis) = self.library().await else {
            return;
        };
        for (path, problems) in &analysis.problems {
            let published = lock(&self.state).library.published.contains(path);
            if problems.is_empty() && !published {
                continue;
            }
            let Some(uri) = self.uri_of(path) else { continue };
            let text = self.text_of(path);
            let lines = text::Lines::new(&text);
            let diagnostics = problems
                .iter()
                .map(|(line, column, message)| {
                    let at = lines.offset(Position::new(line.saturating_sub(1) as u32, 0)) + column.saturating_sub(1);
                    let start = lines.position(at);
                    let end = lines.position(text[at.min(text.len())..].find('\n').map_or(text.len(), |n| at + n));
                    Diagnostic {
                        range: Range::new(start, end),
                        severity: Some(DiagnosticSeverity::ERROR),
                        source: Some("plumb".to_owned()),
                        message: message.clone(),
                        ..Default::default()
                    }
                })
                .collect();
            self.client.publish_diagnostics(uri, diagnostics, None).await;
            let mut state = lock(&self.state);
            if problems.is_empty() {
                state.library.published.remove(path);
            } else {
                state.library.published.insert(path.clone());
            }
        }
    }

    /// What the name at a position of a library file stands for.
    async fn library_name_at(&self, doc: &TextDocumentPositionParams) -> Option<(library::Found, Range)> {
        let path = path_of(&doc.text_document.uri)?;
        if !self.in_library(&path) {
            return None;
        }
        let text = self.text_of(&path);
        let lines = text::Lines::new(&text);
        let analysis = self.library().await?;
        let found = library::name_at(&analysis.declarations, &text, lines.offset(doc.position))?;
        let range = lines.range(found.start..found.end);
        Some((found, range))
    }

    /// The start of `offset` in the file at `path`.
    fn location(&self, path: &Path, offset: usize) -> Option<Location> {
        let text = self.text_of(path);
        let at = text::Lines::new(&text).position(offset);
        Some(Location {
            uri: self.uri_of(path)?,
            range: Range::new(at, at),
        })
    }

    /// Where a place of the tree at `root` is.
    fn place(&self, root: &Path, place: analysis::Place) -> Option<Location> {
        match place {
            analysis::Place::Tree { path, offset } => self.location(&root.join(path), offset),
            analysis::Place::File { path, offset } => self.location(&path, offset),
        }
    }

    /// Notes a change to the file at `path`: its source tree's or the library's.
    fn touched(&self, path: &Path) {
        if self.in_library(path) {
            self.library_changed();
        } else if let Some(root) = root_of(path) {
            self.changed(root);
        }
    }

    /// The open documents of the tree at `root`, by their paths in it.
    fn open_in(&self, root: &Path) -> HashMap<String, String> {
        let state = lock(&self.state);
        state
            .open
            .iter()
            .filter_map(|(p, t)| Some((relative(root, p)?, t.clone())))
            .collect()
    }

    /// The tree's analysis as of its latest change. One analysis runs per change: requests
    /// made while it runs wait for it, and one whose content an earlier analysis read reuses
    /// that.
    async fn analysis(&self, root: &Path) -> Option<Arc<Analysis>> {
        let open = self.open_in(root);
        let (changes, mut waiting, tx) = {
            let mut state = lock(&self.state);
            let tree = state.trees.entry(root.to_path_buf()).or_default();
            let changes = tree.changes;
            if let Some((at, a)) = &tree.analysis
                && *at == changes
            {
                return Some(a.clone());
            }
            match &tree.running {
                Some((at, rx)) if *at == changes => (changes, rx.clone(), None),
                _ => {
                    let (tx, rx) = watch::channel(None);
                    tree.running = Some((changes, rx.clone()));
                    (changes, rx, Some(tx))
                }
            }
        };
        if let Some(tx) = tx {
            let (root, host, state) = (root.to_path_buf(), self.host.clone(), self.state.clone());
            // On a thread of its own, so it finishes and is kept even if this request is
            // cancelled.
            tokio::task::spawn_blocking(move || {
                let analysis = analysis::read(&root, &open).ok().map(|tree| {
                    let hash = content_hash(&tree, host.declarations().as_ref());
                    let known = lock(&state)
                        .trees
                        .get(&root)
                        .and_then(|t| t.by_content.iter().find(|(h, _)| *h == hash).map(|(_, a)| a.clone()));
                    let a = known.unwrap_or_else(|| Arc::new(analyse(&tree, &*host)));
                    (hash, a)
                });
                let mut s = lock(&state);
                let t = s.trees.entry(root).or_default();
                if let Some((hash, a)) = &analysis {
                    t.by_content.retain(|(h, _)| h != hash);
                    t.by_content.push_back((*hash, a.clone()));
                    if t.by_content.len() > BY_CONTENT {
                        t.by_content.pop_front();
                    }
                    if t.changes == changes {
                        t.analysis = Some((changes, a.clone()));
                    }
                }
                if t.running.as_ref().is_some_and(|(at, _)| *at == changes) {
                    t.running = None;
                }
                drop(s);
                let _ = tx.send(Some(analysis.map(|(_, a)| a).unwrap_or_default()));
            });
        }
        waiting.wait_for(Option::is_some).await.ok()?.clone()
    }

    /// Notes a change in the tree at `root`, and publishes its problems once changes settle.
    fn changed(&self, root: PathBuf) {
        let changes = {
            let mut state = lock(&self.state);
            let tree = state.trees.entry(root.clone()).or_default();
            tree.changes += 1;
            tree.changes
        };
        let this = self.clone_handle();
        tokio::spawn(async move {
            tokio::time::sleep(SETTLE).await;
            let current = lock(&this.state).trees.get(&root).map(|t| t.changes);
            if current == Some(changes) {
                this.publish(&root).await;
            }
        });
    }

    fn clone_handle(&self) -> Backend {
        Backend {
            client: self.client.clone(),
            host: self.host.clone(),
            state: self.state.clone(),
        }
    }

    async fn publish(&self, root: &Path) {
        let Some(analysis) = self.analysis(root).await else {
            return;
        };
        let files: BTreeSet<String> = analysis.problems.keys().cloned().collect();
        let cleared: Vec<String> = {
            let mut state = lock(&self.state);
            let tree = state.trees.entry(root.to_path_buf()).or_default();
            let cleared = tree.published.difference(&files).cloned().collect();
            tree.published = files;
            cleared
        };
        for (file, problems) in &analysis.problems {
            let path = root.join(file);
            let Some(uri) = Uri::from_file_path(&path) else {
                continue;
            };
            let text = self.text_of(&path);
            let lines = text::Lines::new(&text);
            let diagnostics = problems
                .iter()
                .map(|p| Diagnostic {
                    range: p.span.as_ref().map_or_else(Range::default, |s| lines.range(s.clone())),
                    severity: Some(if p.warning {
                        DiagnosticSeverity::WARNING
                    } else {
                        DiagnosticSeverity::ERROR
                    }),
                    source: Some("plumb".to_owned()),
                    message: p.message.clone(),
                    ..Default::default()
                })
                .collect();
            self.client.publish_diagnostics(uri, diagnostics, None).await;
        }
        for file in cleared {
            if let Some(uri) = Uri::from_file_path(root.join(file)) {
                self.client.publish_diagnostics(uri, Vec::new(), None).await;
            }
        }
    }

    /// A file's text: the open document's, or what is on disk.
    fn text_of(&self, path: &Path) -> String {
        let state = lock(&self.state);
        if let Some((_, t)) = state.open.iter().find(|(p, _)| library::same_path(p, path)) {
            return t.clone();
        }
        drop(state);
        std::fs::read(path)
            .map(|d| String::from_utf8_lossy(&d).into_owned())
            .unwrap_or_default()
    }

    /// The name at a position of a document, resolved.
    async fn name_at(&self, doc: &TextDocumentPositionParams) -> Option<(Resolved, PathBuf, Range)> {
        let path = path_of(&doc.text_document.uri)?;
        let root = root_of(&path)?;
        let rel = relative(&root, &path)?;
        let text = self.text_of(&path);
        let offset = text::Lines::new(&text).offset(doc.position);
        let analysis = self.analysis(&root).await?;
        let n = analysis.name_at(&rel, offset)?.clone();
        let range = text::Lines::new(&text).range(n.start..n.end);
        Some((n, root, range))
    }
}

impl LanguageServer for Backend {
    async fn initialize(&self, _: InitializeParams) -> Result<InitializeResult> {
        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Options(TextDocumentSyncOptions {
                    open_close: Some(true),
                    change: Some(TextDocumentSyncKind::FULL),
                    save: Some(TextDocumentSyncSaveOptions::Supported(true)),
                    ..Default::default()
                })),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                definition_provider: Some(OneOf::Left(true)),
                document_formatting_provider: Some(OneOf::Left(true)),
                ..Default::default()
            },
            server_info: Some(ServerInfo {
                name: "plumb".to_owned(),
                version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            }),
            ..Default::default()
        })
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let Some(path) = path_of(&params.text_document.uri) else {
            return;
        };
        lock(&self.state).open.insert(path.clone(), params.text_document.text);
        self.touched(&path);
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let Some(path) = path_of(&params.text_document.uri) else {
            return;
        };
        let Some(change) = params.content_changes.into_iter().last() else {
            return;
        };
        lock(&self.state).open.insert(path.clone(), change.text);
        self.touched(&path);
    }

    async fn did_save(&self, params: DidSaveTextDocumentParams) {
        if let Some(path) = path_of(&params.text_document.uri) {
            self.touched(&path);
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let Some(path) = path_of(&params.text_document.uri) else {
            return;
        };
        lock(&self.state).open.remove(&path);
        self.touched(&path);
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        if let Some((found, range)) = self.library_name_at(&params.text_document_position_params).await {
            return Ok(Some(Hover {
                contents: HoverContents::Markup(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: found.hover,
                }),
                range: Some(range),
            }));
        }
        let Some((n, _, range)) = self.name_at(&params.text_document_position_params).await else {
            return Ok(None);
        };
        Ok(Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value: n.hover,
            }),
            range: Some(range),
        }))
    }

    async fn goto_definition(&self, params: GotoDefinitionParams) -> Result<Option<GotoDefinitionResponse>> {
        let position = &params.text_document_position_params;
        if let Some((found, _)) = self.library_name_at(position).await {
            let Some((path, offset)) = found.definition else {
                return Ok(None);
            };
            return Ok(self.location(&path, offset).map(GotoDefinitionResponse::Scalar));
        }
        let Some((n, root, _)) = self.name_at(position).await else {
            return Ok(None);
        };
        Ok(n.definition
            .and_then(|d| self.place(&root, d))
            .map(GotoDefinitionResponse::Scalar))
    }

    async fn formatting(&self, params: DocumentFormattingParams) -> Result<Option<Vec<TextEdit>>> {
        let Some(path) = path_of(&params.text_document.uri) else {
            return Ok(None);
        };
        if self.in_library(&path) {
            let old = self.text_of(&path);
            let text = old.clone();
            let Ok(new) = tokio::task::spawn_blocking(move || library::format(&text)).await else {
                return Ok(None);
            };
            return Ok(Some(if new == old {
                Vec::new()
            } else {
                vec![TextEdit {
                    range: text::Lines::new(&old).range(0..old.len()),
                    new_text: new,
                }]
            }));
        }
        let (Some(root), true) = (root_of(&path), path.extension().is_some_and(|e| e == "sima")) else {
            return Ok(None);
        };
        let Some(rel) = relative(&root, &path) else {
            return Ok(None);
        };
        let open = self.open_in(&root);
        let host = self.host.clone();
        let target = rel.clone();
        let formatted = tokio::task::spawn_blocking(move || {
            let tree = analysis::read(&root, &open).ok()?;
            let base = analysis::game_for(&tree, &*host).map(|g| &g.symbols);
            let mut out = sima_source::format(&tree, base, Some(std::slice::from_ref(&target))).ok()?;
            out.remove(&target)?.ok()
        })
        .await
        .ok()
        .flatten();
        let Some(new) = formatted else { return Ok(None) };
        let old = self.text_of(&path);
        if new == old {
            return Ok(Some(Vec::new()));
        }
        let lines = text::Lines::new(&old);
        Ok(Some(vec![TextEdit {
            range: lines.range(0..old.len()),
            new_text: new,
        }]))
    }
}
