//! Finding a running daemon: the file it writes with its port and session token, and the lock
//! that keeps one daemon per workspace.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

/// What a running daemon writes for its clients.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonFile {
    pub port: u16,
    pub token: String,
    pub pid: u32,
    pub version: String,
    /// The build of the daemon's executable, so clients notice when a newer one replaced it.
    #[serde(default)]
    pub build: String,
}

impl DaemonFile {
    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    pub fn read(path: &Path) -> Option<Self> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }

    /// The daemon described at `path`, if it answers.
    pub fn find(path: &Path) -> Option<Self> {
        let daemon = Self::read(path)?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let answer = agent
            .get(daemon.url("/api/status"))
            .header("Authorization", format!("Bearer {}", daemon.token))
            .call();
        answer.is_ok().then_some(daemon)
    }

    /// The daemon at `path`, started with `start` if none answers.
    pub fn find_or_start(path: &Path, start: &dyn Fn() -> Result<()>) -> Result<Self> {
        if let Some(daemon) = Self::find(path) {
            return Ok(daemon);
        }
        start()?;
        for _ in 0..300 {
            std::thread::sleep(Duration::from_millis(100));
            if let Some(daemon) = Self::find(path) {
                return Ok(daemon);
            }
        }
        bail!("the daemon didn't start in 30 s (see {})", log_path(path).display())
    }

    pub fn post(&self, path: &str, body: &str) -> Result<String> {
        let mut answer = ureq::post(self.url(path))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .send(body)?;
        Ok(answer.body_mut().read_to_string()?)
    }

    /// Asks the daemon to bring its indexes up to date, answering once it has; `None` while
    /// another refresh runs.
    pub fn refresh(&self) -> Result<Option<plumb_api::Refreshed>> {
        let answer = self
            .agent()
            .post(self.url("/api/refresh"))
            .header("Authorization", self.bearer())
            .send_empty()?;
        match answer.status().as_u16() {
            409 => Ok(None),
            _ => Ok(Some(serde_json::from_str(&self.answer(answer)?)?)),
        }
    }

    /// What the daemon serves.
    pub fn status(&self) -> Result<plumb_api::Status> {
        let answer = self
            .agent()
            .get(self.url("/api/status"))
            .header("Authorization", self.bearer())
            .call()?;
        Ok(serde_json::from_str(&self.answer(answer)?)?)
    }

    /// An agent that hands back error responses, which carry the daemon's message.
    fn agent(&self) -> ureq::Agent {
        ureq::Agent::config_builder().http_status_as_error(false).build().into()
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.token)
    }

    /// The body of a successful answer, or the error an unsuccessful one reports.
    fn answer(&self, mut answer: ureq::http::Response<ureq::Body>) -> Result<String> {
        let status = answer.status();
        let body = answer.body_mut().with_config().limit(64 << 20).read_to_string()?;
        if !status.is_success() {
            let message = serde_json::from_str::<plumb_api::ApiError>(&body).map_or(body, |e| e.message);
            bail!("the daemon answered {status}: {message}");
        }
        Ok(body)
    }

    /// Posts an MCP message in session `session`: the answer, and the session an `initialize`
    /// started.
    pub fn post_mcp(&self, body: &str, session: Option<&str>) -> Result<(String, Option<String>)> {
        let mut request = ureq::post(self.url("/mcp"))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");
        if let Some(session) = session {
            request = request.header("Mcp-Session-Id", session);
        }
        let mut answer = request.send(body)?;
        let started = answer
            .headers()
            .get("mcp-session-id")
            .and_then(|h| h.to_str().ok())
            .map(str::to_owned);
        Ok((answer.body_mut().read_to_string()?, started))
    }

    /// Ends MCP session `session`.
    pub fn end_mcp(&self, session: &str) -> Result<()> {
        ureq::delete(self.url("/mcp"))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Mcp-Session-Id", session)
            .call()?;
        Ok(())
    }
}

/// The daemon file of the workspace whose game index is at `game_db`: next to the index.
pub fn daemon_path(game_db: &Path) -> PathBuf {
    game_db.with_extension("daemon.json")
}

/// Where a daemon started in the background writes its output.
pub fn log_path(daemon: &Path) -> PathBuf {
    daemon.with_extension("log")
}

/// Held while a daemon runs, and while `plumb index update` writes the indexes without one; a
/// second holder for the workspace fails to take it.
pub struct Lock {
    _file: File,
}

impl Lock {
    pub fn take(daemon: &Path) -> Result<Self> {
        let path = daemon.with_extension("lock");
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .with_context(|| format!("creating {}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(_) => bail!(
                "another daemon or plumb index update is running for this workspace ({})",
                daemon.display()
            ),
        }
    }
}

/// This executable's build: its size and modification time, which change with every install.
pub fn build() -> String {
    let meta = std::env::current_exe().and_then(std::fs::metadata);
    match meta {
        Ok(m) => {
            let modified = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            format!("{}-{modified}", m.len())
        }
        Err(_) => String::new(),
    }
}

/// A fresh session token: 32 random bytes in hex.
pub fn token() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("no random source: {e}"))?;
    Ok(plumb_core::hash::to_hex(&bytes))
}
