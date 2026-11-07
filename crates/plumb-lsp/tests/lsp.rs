//! A session over in-memory pipes: diagnostics, hover, go to definition and formatting on a
//! source tree in a scratch folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};

struct NoGame;

impl plumb_lsp::Host for NoGame {
    fn game(&self) -> Option<&'static plumb_lsp::Game> {
        None
    }

    fn declarations(&self) -> Option<Arc<sima::library::Declarations>> {
        None
    }
}

const A: &str = "#[bhav(0x1000, name = \"A\")]\nfn a() -> bool {\n    b()?;\n    true\n}\n";

/// A tree whose `.sima` tree "A" calls the `.sasm` tree "B".
fn tree(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("plumb-lsp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (path, text) in [
        ("package.toml", "index = \"long\"\nnames = \"package\"\n"),
        ("o/group.toml", "group = 0xFFFFFFFF\n"),
        (
            "o/objd/1.toml",
            "instance = 0x41A7\nversion = 0x8C\ntype = \"normal\"\nguid = 1\n",
        ),
        (
            "o/bhav/1001 b.sasm",
            "bhav 0x1001 \"B\" {\n    temp[0] = 3 -> true\n}\n",
        ),
        ("o/bhav/1000 a.sima", A),
    ] {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    root
}

fn uri(path: &Path) -> String {
    tower_lsp_server::ls_types::Uri::from_file_path(path)
        .unwrap()
        .as_str()
        .to_owned()
}

struct Client {
    write: WriteHalf<DuplexStream>,
    read: BufReader<ReadHalf<DuplexStream>>,
    id: i64,
}

impl Client {
    async fn send(&mut self, message: Value) {
        let body = message.to_string();
        let frame = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        self.write.write_all(frame.as_bytes()).await.unwrap();
    }

    async fn receive(&mut self) -> Value {
        let mut len = 0;
        loop {
            let mut line = String::new();
            self.read.read_line(&mut line).await.unwrap();
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some(n) = line.strip_prefix("Content-Length: ") {
                len = n.parse().unwrap();
            }
        }
        let mut body = vec![0; len];
        self.read.read_exact(&mut body).await.unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let id = self.id;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        loop {
            let m = self.receive().await;
            if m["id"] == id {
                return m["result"].clone();
            }
        }
    }

    async fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}))
            .await;
    }

    /// The next diagnostics published for `uri`.
    async fn diagnostics(&mut self, uri: &str) -> Vec<Value> {
        let wait = async {
            loop {
                let m = self.receive().await;
                if m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"].as_str() == Some(uri) {
                    return m["params"]["diagnostics"].as_array().cloned().unwrap_or_default();
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(30), wait)
            .await
            .expect("diagnostics in time")
    }
}

async fn session() -> Client {
    session_with(Arc::new(NoGame)).await
}

async fn session_with(host: Arc<dyn plumb_lsp::Host>) -> Client {
    let (client, server) = tokio::io::duplex(1 << 20);
    let (server_read, server_write) = tokio::io::split(server);
    tokio::spawn(plumb_lsp::serve(server_read, server_write, host));
    let (read, write) = tokio::io::split(client);
    let mut c = Client {
        write,
        read: BufReader::new(read),
        id: 0,
    };
    let init = c.request("initialize", json!({"capabilities": {}})).await;
    assert_eq!(init["capabilities"]["hoverProvider"], true);
    c.notify("initialized", json!({})).await;
    c
}

/// The position of the first `needle` in `text`, as LSP counts it (ASCII here).
fn at(text: &str, needle: &str) -> Value {
    let i = text.find(needle).unwrap();
    let line = text[..i].matches('\n').count();
    let col = i - text[..i].rfind('\n').map_or(0, |n| n + 1);
    json!({"line": line, "character": col})
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_checks_hovers_goes_to_definitions_and_formats() {
    let root = tree("session");
    let a = root.join("o/bhav/1000 a.sima");
    let a_uri = uri(&a);
    let mut c = session().await;

    let broken = A.replace("b()?;", "nope();");
    c.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": a_uri, "languageId": "sima", "version": 1, "text": broken}}),
    )
    .await;
    let found = c.diagnostics(&a_uri).await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0]["message"].as_str().unwrap().contains("nope"), "{found:?}");

    c.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": a_uri, "version": 2}, "contentChanges": [{"text": A}]}),
    )
    .await;
    assert_eq!(c.diagnostics(&a_uri).await, Vec::<Value>::new(), "cleared once fixed");

    let position = json!({"textDocument": {"uri": a_uri}, "position": at(A, "b()")});
    let hover = c.request("textDocument/hover", position.clone()).await;
    let text = hover["contents"]["value"].as_str().unwrap();
    assert!(text.contains("0x1001") && text.contains("\"B\""), "{text}");
    let def = c.request("textDocument/definition", position).await;
    assert!(def["uri"].as_str().unwrap().ends_with("1001%20b.sasm"), "{def}");
    assert_eq!(def["range"]["start"], json!({"line": 0, "character": 0}));

    let messy = A.replace("    b()?;", "  b()?;   // why");
    c.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": a_uri, "version": 3}, "contentChanges": [{"text": messy}]}),
    )
    .await;
    let edits = c
        .request(
            "textDocument/formatting",
            json!({"textDocument": {"uri": a_uri}, "options": {"tabSize": 4, "insertSpaces": true}}),
        )
        .await;
    assert_eq!(edits[0]["newText"], A.replace("b()?;", "b()?;  // why"));
    let _ = std::fs::remove_dir_all(&root);
}

/// The library in a scratch folder.
struct Lib(PathBuf);

impl plumb_lsp::Host for Lib {
    fn game(&self) -> Option<&'static plumb_lsp::Game> {
        None
    }

    fn declarations(&self) -> Option<Arc<sima::library::Declarations>> {
        None
    }

    fn library_folders(&self) -> Vec<PathBuf> {
        vec![self.0.clone()]
    }
}

const LIBRARY: &str = "/// How much a Sim likes it.\nenum Like { Hate, Love }\n\n#[group(0x7F000001)]\nimpl Thing {\n    /// The best one.\n    #[bhav(0x2001)]\n    extern fn best(me: Person) -> Like;\n}\n";

#[tokio::test(flavor = "multi_thread")]
async fn library_files_get_problems_hovers_definitions_and_formatting() {
    let root = std::env::temp_dir().join(format!("plumb-lsp-library-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("thing.sima");
    std::fs::write(&file, LIBRARY).unwrap();
    let file_uri = uri(&file);

    let (client, server) = tokio::io::duplex(1 << 20);
    let (server_read, server_write) = tokio::io::split(server);
    tokio::spawn(plumb_lsp::serve(server_read, server_write, Arc::new(Lib(root.clone()))));
    let (read, write) = tokio::io::split(client);
    let mut c = Client {
        write,
        read: BufReader::new(read),
        id: 0,
    };
    c.request("initialize", json!({"capabilities": {}})).await;
    c.notify("initialized", json!({})).await;

    let broken = LIBRARY.replace("-> Like;", "-> Like");
    c.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": file_uri, "languageId": "sima", "version": 1, "text": broken}}),
    )
    .await;
    let found = c.diagnostics(&file_uri).await;
    assert!(!found.is_empty(), "a problem for the missing semicolon");

    c.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": file_uri, "version": 2}, "contentChanges": [{"text": LIBRARY}]}),
    )
    .await;
    assert_eq!(
        c.diagnostics(&file_uri).await,
        Vec::<Value>::new(),
        "cleared once fixed"
    );

    let position = json!({"textDocument": {"uri": file_uri}, "position": at(LIBRARY, "Like;")});
    let hover = c.request("textDocument/hover", position.clone()).await;
    let text = hover["contents"]["value"].as_str().unwrap();
    assert!(
        text.contains("enum Like { Hate, Love }") && text.contains("How much"),
        "{text}"
    );
    let def = c.request("textDocument/definition", position).await;
    assert_eq!(def["range"]["start"]["line"], 1, "{def}");

    let hover = c
        .request(
            "textDocument/hover",
            json!({"textDocument": {"uri": file_uri}, "position": at(LIBRARY, "best(")}),
        )
        .await;
    let text = hover["contents"]["value"].as_str().unwrap();
    assert!(
        text.contains("plumb:tree/7F000001/2001") && text.contains("The best one."),
        "{text}"
    );

    let messy = LIBRARY
        .replace("    extern fn", "extern fn")
        .replace("}\n", "}   \n\n\n");
    c.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": file_uri, "version": 3}, "contentChanges": [{"text": messy}]}),
    )
    .await;
    let edits = c
        .request(
            "textDocument/formatting",
            json!({"textDocument": {"uri": file_uri}, "options": {"tabSize": 4, "insertSpaces": true}}),
        )
        .await;
    assert_eq!(edits[0]["newText"], LIBRARY);
    let _ = std::fs::remove_dir_all(&root);
}

/// Counts how often an analysis asks for the library: twice when it builds the tree (for its
/// content hash and its names), once when an earlier analysis of the same content serves it.
struct Counting(std::sync::atomic::AtomicUsize);

impl plumb_lsp::Host for Counting {
    fn game(&self) -> Option<&'static plumb_lsp::Game> {
        None
    }

    fn declarations(&self) -> Option<Arc<sima::library::Declarations>> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        None
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn analyses_are_shared_and_kept_by_content() {
    let root = tree("shared");
    let a_uri = uri(&root.join("o/bhav/1000 a.sima"));
    let host = Arc::new(Counting(Default::default()));
    let mut c = session_with(host.clone()).await;
    let count = || host.0.load(std::sync::atomic::Ordering::SeqCst);
    // Texts with a problem, so every analysis publishes diagnostics.
    let first = A.replace("b()?;", "nope();");
    let second = A.replace("b()?;", "nope2();");
    let change = |version: i64, text: &str| json!({"textDocument": {"uri": a_uri, "version": version}, "contentChanges": [{"text": text}]});

    c.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": a_uri, "languageId": "sima", "version": 1, "text": first}}),
    )
    .await;
    c.diagnostics(&a_uri).await;
    assert_eq!(count(), 2, "built once");
    c.notify("textDocument/didChange", change(2, &second)).await;
    c.diagnostics(&a_uri).await;
    assert_eq!(count(), 4, "built again for new text");
    c.notify("textDocument/didChange", change(3, &first)).await;
    c.diagnostics(&a_uri).await;
    assert_eq!(count(), 5, "the first text's analysis serves it again");

    // Two hovers right after a change wait for one analysis.
    let edited = format!(
        "{A}
"
    );
    c.notify("textDocument/didChange", change(4, &edited)).await;
    let position = json!({"textDocument": {"uri": a_uri}, "position": at(&first, "nope")});
    for id in [100, 101] {
        c.send(json!({"jsonrpc": "2.0", "id": id, "method": "textDocument/hover", "params": position}))
            .await;
    }
    let mut answered = 0;
    while answered < 2 {
        let m = c.receive().await;
        if m["id"] == 100 || m["id"] == 101 {
            assert!(
                m["result"]["contents"]["value"].as_str().unwrap().contains("0x1001"),
                "{m}"
            );
            answered += 1;
        }
    }
    c.diagnostics(&a_uri).await;
    assert_eq!(count(), 7, "one analysis for both hovers and the diagnostics");
    let _ = std::fs::remove_dir_all(&root);
}
