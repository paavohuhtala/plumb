//! The MCP sessions talking to the daemon, announced to the web UI as agent events: a session
//! starts with `initialize` and carries its id in the `Mcp-Session-Id` header, calls tools, and
//! ends with a `DELETE /mcp` or by going idle. An idle session is forgotten after [`FORGET`].

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use plumb_api as api;
use tokio::sync::broadcast;

use crate::cache::lock;

/// How long a session may go without a request before it counts as gone.
pub const IDLE: Duration = Duration::from_secs(30 * 60);

/// How long a session is remembered after its last request, so a client coming back keeps its
/// name.
pub const FORGET: Duration = Duration::from_secs(24 * 60 * 60);

/// What a session that comes back with an id this daemon didn't give out is called.
const UNKNOWN: &str = "unknown";

struct Session {
    client_name: String,
    last_seen: Instant,
    /// False once it went idle; a request brings it back.
    live: bool,
    tool: Option<String>,
    uri: Option<String>,
}

/// The sessions by id, and the channel their events go out on.
pub struct Agents {
    sessions: Mutex<HashMap<String, Session>>,
    pub events: broadcast::Sender<api::AgentEvent>,
}

impl Default for Agents {
    fn default() -> Self {
        Self {
            sessions: Mutex::default(),
            events: broadcast::channel(64).0,
        }
    }
}

impl Agents {
    /// Starts a session for the client `client_name` and gives its id.
    pub fn connect(&self, client_name: &str) -> String {
        let id = new_id();
        lock(&self.sessions).insert(
            id.clone(),
            Session {
                client_name: client_name.to_owned(),
                last_seen: Instant::now(),
                live: true,
                tool: None,
                uri: None,
            },
        );
        self.send(&id, client_name, api::AgentStatus::Connected, None, None);
        id
    }

    /// Notes a request from session `id`. A session that went idle comes back, and one this
    /// daemon doesn't know, such as one started before it restarted, is taken on.
    pub fn seen(&self, id: &str) {
        let back = {
            let mut sessions = lock(&self.sessions);
            let session = sessions.entry(id.to_owned()).or_insert_with(|| Session {
                client_name: UNKNOWN.to_owned(),
                last_seen: Instant::now(),
                live: false,
                tool: None,
                uri: None,
            });
            session.last_seen = Instant::now();
            let back = !session.live;
            session.live = true;
            back.then(|| session.client_name.clone())
        };
        if let Some(name) = back {
            self.send(id, &name, api::AgentStatus::Connected, None, None);
        }
    }

    /// Announces session `id` calling `tool` on `uri`.
    pub fn called(&self, id: &str, tool: &str, uri: Option<String>) {
        self.seen(id);
        let name = {
            let mut sessions = lock(&self.sessions);
            let Some(session) = sessions.get_mut(id) else { return };
            session.tool = Some(tool.to_owned());
            session.uri.clone_from(&uri);
            session.client_name.clone()
        };
        self.send(id, &name, api::AgentStatus::Called, Some(tool.to_owned()), uri);
    }

    /// Ends session `id`; false if there is none.
    pub fn disconnect(&self, id: &str) -> bool {
        let Some(session) = lock(&self.sessions).remove(id) else {
            return false;
        };
        if session.live {
            self.send(id, &session.client_name, api::AgentStatus::Disconnected, None, None);
        }
        true
    }

    /// Announces the sessions without a request for [`IDLE`] as gone, and forgets the ones
    /// without one for [`FORGET`].
    pub fn sweep(&self) {
        self.sweep_at(Instant::now());
    }

    fn sweep_at(&self, now: Instant) {
        let gone: Vec<(String, String)> = {
            let mut sessions = lock(&self.sessions);
            let gone = sessions
                .iter_mut()
                .filter(|(_, s)| s.live && now.saturating_duration_since(s.last_seen) >= IDLE)
                .map(|(id, s)| {
                    s.live = false;
                    (id.clone(), s.client_name.clone())
                })
                .collect();
            sessions.retain(|_, s| now.saturating_duration_since(s.last_seen) < FORGET);
            gone
        };
        for (id, name) in gone {
            self.send(&id, &name, api::AgentStatus::Disconnected, None, None);
        }
    }

    /// The connected sessions, with their last tool calls.
    pub fn list(&self) -> Vec<api::Agent> {
        let mut out: Vec<api::Agent> = lock(&self.sessions)
            .iter()
            .filter(|(_, s)| s.live)
            .map(|(id, s)| api::Agent {
                session: id.clone(),
                client_name: s.client_name.clone(),
                tool: s.tool.clone(),
                uri: s.uri.clone(),
            })
            .collect();
        out.sort_by(|a, b| {
            a.client_name
                .cmp(&b.client_name)
                .then_with(|| a.session.cmp(&b.session))
        });
        out
    }

    fn send(&self, id: &str, name: &str, status: api::AgentStatus, tool: Option<String>, uri: Option<String>) {
        let _ = self.events.send(api::AgentEvent::Agent {
            session: id.to_owned(),
            client_name: name.to_owned(),
            status,
            tool,
            uri,
        });
    }
}

/// A fresh session id: 16 random bytes in hex.
fn new_id() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        // Ids only tell sessions apart; the token guards the daemon.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        bytes = nanos.to_le_bytes();
    }
    plumb_core::hash::to_hex(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(e: &api::AgentEvent) -> (api::AgentStatus, &str, Option<&str>) {
        let api::AgentEvent::Agent {
            status,
            client_name,
            tool,
            ..
        } = e;
        (*status, client_name.as_str(), tool.as_deref())
    }

    #[test]
    fn announces_sessions_coming_calling_and_going() {
        let agents = Agents::default();
        let mut events = agents.events.subscribe();
        let id = agents.connect("claude-code");
        agents.called(&id, "read", Some("plumb:BHAV/7FD46CD0/2042".to_owned()));
        let listed = agents.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].uri.as_deref(), Some("plumb:BHAV/7FD46CD0/2042"));

        // Idle sessions go, and come back on their next request.
        agents.sweep_at(Instant::now() + IDLE);
        assert!(agents.list().is_empty());
        agents.seen(&id);
        assert!(agents.disconnect(&id));
        assert!(!agents.disconnect(&id));

        // An id from before a restart is taken on.
        agents.called("old", "search", None);

        let got: Vec<_> = std::iter::from_fn(|| events.try_recv().ok()).collect();
        let got: Vec<_> = got.iter().map(status).collect();
        use api::AgentStatus::*;
        assert_eq!(
            got,
            [
                (Connected, "claude-code", None),
                (Called, "claude-code", Some("read")),
                (Disconnected, "claude-code", None),
                (Connected, "claude-code", None),
                (Disconnected, "claude-code", None),
                (Connected, UNKNOWN, None),
                (Called, UNKNOWN, Some("search")),
            ]
        );
    }

    #[test]
    fn forgets_long_idle_sessions() {
        let agents = Agents::default();
        let id = agents.connect("claude-code");
        agents.called("stranger", "read", None);
        agents.sweep_at(Instant::now() + IDLE);
        assert_eq!(lock(&agents.sessions).len(), 2);
        // Back within the day, it keeps its name.
        agents.seen(&id);
        assert_eq!(agents.list()[0].client_name, "claude-code");
        agents.sweep_at(Instant::now() + FORGET);
        assert!(lock(&agents.sessions).is_empty());
        assert!(!agents.disconnect(&id));
    }
}
