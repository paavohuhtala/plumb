//! `/lsp`: the language server for mod sources ([`plumb_lsp`]), one session per websocket.
//! Binary messages carry the LSP stream's bytes, framing included, as `plumb lsp` pipes them
//! from an editor's stdio.

use std::sync::{Arc, OnceLock};

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use std::path::PathBuf;

use plumb_core::Package;
use sima::library::{Declarations, Library, Problem};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::http::AppState;
use crate::workspace::Workspace;

pub async fn lsp(State(state): State<Arc<AppState>>, upgrade: WebSocketUpgrade) -> Response {
    let host = Arc::new(Host {
        ws: state.ws.clone(),
        game: OnceLock::new(),
    });
    upgrade.on_upgrade(move |socket| session(socket, host))
}

async fn session(mut socket: WebSocket, host: Arc<Host>) {
    let (mut to_server, server_in) = tokio::io::duplex(1 << 16);
    let (server_out, mut from_server) = tokio::io::duplex(1 << 16);
    tokio::spawn(plumb_lsp::serve(server_in, server_out, host));
    let mut buf = vec![0; 1 << 16];
    loop {
        tokio::select! {
            m = socket.recv() => {
                let bytes = match m {
                    Some(Ok(Message::Binary(b))) => b.to_vec(),
                    Some(Ok(Message::Text(t))) => t.as_bytes().to_vec(),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    _ => break,
                };
                if to_server.write_all(&bytes).await.is_err() {
                    break;
                }
            }
            n = from_server.read(&mut buf) => match n {
                Ok(n) if n > 0 => {
                    if socket.send(Message::Binary(buf[..n].to_vec().into())).await.is_err() {
                        break;
                    }
                }
                _ => break,
            },
        }
    }
}

/// The game and the library, as the daemon has them.
struct Host {
    ws: Arc<Workspace>,
    game: OnceLock<Option<Arc<Package>>>,
}

impl plumb_lsp::Host for Host {
    fn game(&self) -> Option<Arc<Package>> {
        self.game
            .get_or_init(|| {
                let path = plumb_core::install::find_uc_packs(&self.ws.setup.game_dir)
                    .into_iter()
                    .rev()
                    .map(|p| p.data_dir.join("Res/Objects/objects.package"))
                    .find(|p| p.is_file())?;
                match crate::budget::read(&path) {
                    Ok(package) => Some(Arc::new(package)),
                    Err(e) => {
                        eprintln!("lsp: {e:#}");
                        None
                    }
                }
            })
            .clone()
    }

    fn declarations(&self) -> Option<Arc<Declarations>> {
        let generation = self.ws.generation();
        self.ws
            .with_index(|index| self.ws.library.snapshot(index, generation))
            .ok()
            .map(|s| s.declarations)
    }

    fn library_folders(&self) -> Vec<PathBuf> {
        self.ws.library.folders().to_vec()
    }

    fn resolve_library(&self, library: &Library) -> (Declarations, Vec<Problem>) {
        self.ws
            .with_index(|index| crate::library::resolve(library, index))
            .unwrap_or_else(|_| {
                let d = library.resolve(&|_| None);
                let problems = library.problems().chain(&d.problems).cloned().collect();
                (d, problems)
            })
    }
}
