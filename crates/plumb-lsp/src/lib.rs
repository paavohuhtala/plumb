//! The language server for mod sources ([vscode-design.md](../../../docs/vscode-design.md#language-server)):
//! a source tree's problems as `plumb check` reports them, formatting as `plumb fmt` does, and
//! hover and go to definition for the names of `.sima` files.
//!
//! [`serve`] runs one session over any byte stream speaking LSP's framing; the daemon serves it
//! on `/lsp`, and `plumb lsp` connects an editor's stdio to that.

mod analysis;
mod text;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use plumb_core::Package;
use plumb_source::{MANIFEST, PackageSymbols};
use sima::library::Declarations;
use tokio::io::{AsyncRead, AsyncWrite};
use tower_lsp_server::jsonrpc::Result;
use tower_lsp_server::ls_types::*;
use tower_lsp_server::{Client, LanguageServer, LspService, Server};

pub use analysis::{Analysis, Problem, Resolved, analyse};

/// What a session reads besides the files: the daemon's game and library.
pub trait Host: Send + Sync + 'static {
    /// The game's objects.package, for trees whose manifest needs the game's names.
    fn game(&self) -> Option<Arc<Package>>;
    /// The library's declarations, which hovers show and definitions go to.
    fn declarations(&self) -> Option<Arc<Declarations>>;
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
}

#[derive(Default)]
struct Tree {
    changes: u64,
    analysis: Option<(u64, Arc<Analysis>)>,
    /// The files diagnostics were published for, to clear when they have none.
    published: BTreeSet<String>,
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
    /// The open documents of the tree at `root`, by their paths in it.
    fn open_in(&self, root: &Path) -> HashMap<String, String> {
        let state = lock(&self.state);
        state
            .open
            .iter()
            .filter_map(|(p, t)| Some((relative(root, p)?, t.clone())))
            .collect()
    }

    /// The tree's analysis as of its latest change.
    async fn analysis(&self, root: &Path) -> Option<Arc<Analysis>> {
        let changes = {
            let state = lock(&self.state);
            let tree = state.trees.get(root);
            let changes = tree.map_or(0, |t| t.changes);
            if let Some((at, a)) = tree.and_then(|t| t.analysis.as_ref())
                && *at == changes
            {
                return Some(a.clone());
            }
            changes
        };
        let open = self.open_in(root);
        let (root_owned, host) = (root.to_path_buf(), self.host.clone());
        let analysis = tokio::task::spawn_blocking(move || {
            let tree = analysis::read(&root_owned, &open).ok()?;
            Some(Arc::new(analyse(&tree, &*host)))
        })
        .await
        .ok()
        .flatten()?;
        let mut state = lock(&self.state);
        let tree = state.trees.entry(root.to_path_buf()).or_default();
        if tree.changes == changes {
            tree.analysis = Some((changes, analysis.clone()));
        }
        Some(analysis)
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
        if let Some(t) = lock(&self.state).open.get(path) {
            return t.clone();
        }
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
        if let Some(root) = root_of(&path) {
            self.changed(root);
        }
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let Some(path) = path_of(&params.text_document.uri) else {
            return;
        };
        let Some(change) = params.content_changes.into_iter().last() else {
            return;
        };
        lock(&self.state).open.insert(path.clone(), change.text);
        if let Some(root) = root_of(&path) {
            self.changed(root);
        }
    }

    async fn did_save(&self, params: DidSaveTextDocumentParams) {
        if let Some(root) = path_of(&params.text_document.uri).as_deref().and_then(root_of) {
            self.changed(root);
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let Some(path) = path_of(&params.text_document.uri) else {
            return;
        };
        lock(&self.state).open.remove(&path);
        if let Some(root) = root_of(&path) {
            self.changed(root);
        }
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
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
        let Some((n, root, _)) = self.name_at(&params.text_document_position_params).await else {
            return Ok(None);
        };
        let (path, offset) = match n.definition {
            Some(analysis::Place::Tree { path, offset }) => (root.join(path), offset),
            Some(analysis::Place::File { path, offset }) => (path, offset),
            None => return Ok(None),
        };
        let text = self.text_of(&path);
        let at = text::Lines::new(&text).position(offset);
        let Some(uri) = Uri::from_file_path(&path) else {
            return Ok(None);
        };
        Ok(Some(GotoDefinitionResponse::Scalar(Location {
            uri,
            range: Range::new(at, at),
        })))
    }

    async fn formatting(&self, params: DocumentFormattingParams) -> Result<Option<Vec<TextEdit>>> {
        let Some(path) = path_of(&params.text_document.uri) else {
            return Ok(None);
        };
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
            let game = analysis::game_for(&tree, &*host);
            let base = game.as_deref().map(|g| PackageSymbols::new(g));
            let mut out = sima_source::format(&tree, base.as_ref(), Some(std::slice::from_ref(&target))).ok()?;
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
