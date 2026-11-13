//! `plumb daemon run`: one daemon per workspace holding the install's indexes, answering the web UI
//! over HTTP and a websocket, agents over MCP, and the stdio proxies that start it. Design:
//! `docs/ide-design.md#the-daemon`.

pub mod agents;
pub mod annotations;
pub mod budget;
pub mod bytediff;
pub mod cache;
pub mod catalog;
pub mod cloning;
pub mod colours;
pub mod conflicts;
pub mod daemon;
pub mod entity;
pub mod game;
pub mod game_mods;
pub mod glb;
pub mod graph;
mod http;
pub mod image;
pub mod language;
pub mod library;
mod lsp;
pub mod lua;
mod mcp;
pub mod model;
pub mod mods;
pub mod open;
pub mod packs;
pub mod patterns;
pub mod saves;
pub mod source;
pub mod text;
pub mod thumbnail;
pub mod vm_errors;
pub mod workspace;

use std::io::{BufRead as _, Write as _};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use tokio::sync::Notify;

pub use daemon::{DaemonFile, daemon_path, log_path};
pub use mcp::{Http as ToolHttp, http_arguments, input_schema_of, mcp_arguments, tool_names as mcp_tool_names};
pub use workspace::{Setup, Workspace};

/// Serves `setup` on 127.0.0.1 at `port` (any free one if 0) until interrupted or asked to stop,
/// updating the indexes in the background first.
pub fn serve(setup: Setup, port: u16) -> Result<()> {
    let daemon = daemon_path(&setup.paths.game);
    let _lock = daemon::Lock::take(&daemon)?;
    let ws = Arc::new(Workspace::new(setup)?);
    // Decompiling and compiling trees recurses over their nesting, which the decompiler and the
    // parser keep within sima::parse::MAX_NESTING; the stack leaves room for that in every
    // worker and blocking thread.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(16 << 20)
        .build()?;
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .context("binding the daemon's port")?;
        let port = listener.local_addr()?.port();
        let token = daemon::token()?;
        let file = DaemonFile {
            port,
            token: token.clone(),
            pid: std::process::id(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            build: daemon::build(),
        };
        std::fs::write(&daemon, serde_json::to_string_pretty(&file)?)
            .with_context(|| format!("writing {}", daemon.display()))?;
        eprintln!("plumb daemon: http://127.0.0.1:{port} ({})", daemon.display());

        let refresher = ws.clone();
        tokio::task::spawn_blocking(move || refresher.refresh());
        let sweeper = ws.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(std::time::Duration::from_secs(60));
            loop {
                every.tick().await;
                sweeper.agents.sweep();
            }
        });

        let watcher = ws.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(game::WATCH_EVERY);
            loop {
                every.tick().await;
                let ws = watcher.clone();
                let _ =
                    tokio::task::spawn_blocking(move || game::watch_once(&ws, plumb_debugger_protocol::running_pipes))
                        .await;
            }
        });

        let state = Arc::new(http::AppState {
            ws,
            token,
            port,
            shutdown: Notify::new(),
        });
        let app = http::router(state.clone());
        let stop = async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = state.shutdown.notified() => {}
            }
        };
        let served = axum::serve(listener, app).with_graceful_shutdown(stop).await;
        if DaemonFile::read(&daemon).is_some_and(|d| d.pid == std::process::id()) {
            let _ = std::fs::remove_file(&daemon);
        }
        eprintln!("plumb daemon: stopped");
        Ok(served?)
    })
}

/// Asks the daemon at `daemon` to stop; false if none is running.
pub fn stop(daemon: &Path) -> Result<bool> {
    match DaemonFile::find(daemon) {
        Some(d) => {
            d.post("/api/shutdown", "")?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// `plumb mcp`: forwards MCP messages, one JSON-RPC message per line, from stdin to the daemon at
/// `daemon` and its answers to stdout, starting it with `start` if none is running, and again
/// if it goes away. When the daemon it reaches is another build than before, it tells the
/// client the tool list changed, so an update shows up without restarting the session. The
/// client's session is the proxy's: it starts again on a restarted daemon, and ends with stdin.
pub fn proxy_mcp(daemon: &Path, start: &dyn Fn() -> Result<()>) -> Result<()> {
    let mut found: Option<DaemonFile> = None;
    let mut build: Option<String> = None;
    let mut session: Option<String> = None;
    let mut initialize: Option<String> = None;
    let stdout = std::io::stdout();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let is_initialize = serde_json::from_str::<Value>(&line)
            .is_ok_and(|m| m.get("method").and_then(Value::as_str) == Some("initialize"));
        if is_initialize {
            initialize = Some(line.clone());
        }
        let mut answer = Err(anyhow::anyhow!("no daemon"));
        for _ in 0..2 {
            let d = match found.take() {
                Some(d) => d,
                None => match DaemonFile::find_or_start(daemon, start) {
                    Ok(d) => {
                        // A daemon started since knows the session by id only: start it again.
                        if let Some(init) = initialize.as_deref().filter(|_| !is_initialize)
                            && let Ok((_, Some(started))) = d.post_mcp(init, None)
                        {
                            session = Some(started);
                        }
                        d
                    }
                    Err(e) => {
                        answer = Err(e);
                        break;
                    }
                },
            };
            answer = d.post_mcp(&line, session.as_deref()).map(|(body, started)| {
                if started.is_some() {
                    session = started;
                }
                body
            });
            if answer.is_ok() {
                found = Some(d);
                break;
            }
        }
        let answer = match answer {
            Ok(body) => body,
            // A request gets an error response; a notification or response has no answer.
            Err(e) => match serde_json::from_str::<Value>(&line)
                .ok()
                .and_then(|m| m.get("id").cloned())
            {
                Some(id) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": format!("{e:#}")}})
                    .to_string(),
                None => String::new(),
            },
        };
        let mut out = stdout.lock();
        if !answer.trim().is_empty() {
            writeln!(out, "{}", answer.trim())?;
        }
        if let Some(d) = &found {
            if build.as_ref().is_some_and(|b| *b != d.build) {
                writeln!(
                    out,
                    "{}",
                    json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"})
                )?;
            }
            build = Some(d.build.clone());
        }
        out.flush()?;
    }
    if let (Some(d), Some(session)) = (&found, &session) {
        let _ = d.end_mcp(session);
    }
    Ok(())
}
