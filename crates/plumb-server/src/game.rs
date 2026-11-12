//! The running game's VM errors: fetched from the debugger plugin over its control pipe and
//! placed in the game index, so a frame reads as a resource, a name and a line instead of a tree
//! ID. Design: `docs/debugger.md`. The daemon keeps nothing: the plugin is the session's store,
//! and a client's `since` cursor picks up where it left off.
//!
//! A tree ID doesn't say which group the tree is in; the frame's tree table does, by the GUID of
//! the object definition it belongs to:
//!
//! - below `0x1000`: a global tree, in the global group;
//! - `0x1000` to `0x1FFF`: private to the object, in the group of the object's OBJD;
//! - from `0x2000`: semi-global, in the group the object's group names in its GLOB.

use std::collections::HashMap;
use std::fmt::Write as _;

use anyhow::Result;
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use plumb_api as api;
use plumb_core::TypeId;
use plumb_db::{GLOBAL_GROUP, GroupQuery, Groups, Index, KeyQuery};
use plumb_debugger_protocol::{self as protocol, ErrorsReply, ErrorsRequest};
use plumb_resources::Bhav;
use simantics_asm::Context;

use crate::http::{Args, Failure, Shared, blocking};
use crate::mcp::{Http, Tool, tool};
use crate::workspace::Workspace;

/// The MCP tools that read the running game, each with the `plumb game` command that is the same
/// operation. They have no `plumb resource` command.
pub const GAME_TOOLS: [(&str, &str); 1] = [("game_errors", "errors")];

/// Where a game's errors come from: its plugin's control pipe, or a fake in tests.
pub trait ErrorSource {
    fn errors(&mut self, request: &ErrorsRequest) -> Result<ErrorsReply>;
}

/// The control pipe of a running game: the one with this process ID, or the first found.
pub struct Pipe {
    process: Option<u32>,
}

impl Pipe {
    pub fn new(process: Option<u32>) -> Self {
        Pipe { process }
    }
}

impl ErrorSource for Pipe {
    fn errors(&mut self, request: &ErrorsRequest) -> Result<ErrorsReply> {
        let mut client = protocol::Client::connect(self.process)?;
        Ok(client.request(request)?)
    }
}

/// The process IDs of the games whose control pipes are among `pipes`, ascending.
pub fn processes(pipes: &[String]) -> Vec<u32> {
    let mut processes: Vec<u32> = pipes
        .iter()
        .filter_map(|name| name.strip_prefix(protocol::PIPE_PREFIX)?.parse().ok())
        .collect();
    processes.sort_unstable();
    processes.dedup();
    processes
}

/// How often the daemon looks for games.
pub const WATCH_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

/// One look for games: lists the control pipes with `list` and records the processes, which
/// announces a change to the web UI. A listing that fails counts as no game, since the pipe
/// folder is Windows's.
pub fn watch_once(ws: &Workspace, list: impl FnOnce() -> std::io::Result<Vec<String>>) {
    ws.set_game_processes(processes(&list().unwrap_or_default()));
}

/// The game's errors for `request`, placed in the index; [`no_game`] when none runs.
pub fn game_errors(
    ws: &Workspace,
    source: &mut dyn ErrorSource,
    request: &api::GameErrorsRequest,
) -> Result<api::GameErrors> {
    match fetch(source, request)? {
        Some(reply) => ws.with_groups(|index, groups| resolve(index, groups, reply)),
        None => Ok(no_game()),
    }
}

/// The answer when no game with the plugin runs: not an error, since a client asks while the
/// game starts and stops.
pub fn no_game() -> api::GameErrors {
    api::GameErrors {
        running: false,
        next: 0,
        dropped: 0,
        errors: Vec::new(),
    }
}

/// Asks the game for the errors `request` names; `None` when no game with the plugin runs, or
/// none with the requested process ID.
pub fn fetch(source: &mut dyn ErrorSource, request: &api::GameErrorsRequest) -> Result<Option<ErrorsReply>> {
    let asked = source.errors(&ErrorsRequest {
        since: request.since.unwrap_or(0),
        limit: request.limit.get() as u8,
        history: request.history.get() as u16,
    });
    match asked {
        Ok(reply) => Ok(Some(reply)),
        Err(e)
            if matches!(
                e.downcast_ref::<protocol::Error>(),
                Some(protocol::Error::NoGame | protocol::Error::NoSuchGame(_))
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(e.context("reading the running game's errors")),
    }
}

/// The plugin's reply with each frame and step located in the index.
pub fn resolve(index: &Index, groups: &Groups, reply: ErrorsReply) -> Result<api::GameErrors> {
    let mut trees = Trees::new(index, groups);
    let mut errors = Vec::with_capacity(reply.errors.len());
    for error in reply.errors {
        // The owner of a tree is known from the frames that run in its tree table. A step has no
        // owner of its own, so one is placed through a frame of the same tree, if there is one.
        let owners: HashMap<u16, u32> = error
            .frames
            .iter()
            .filter_map(|f| Some((f.tree, f.owner_guid?)))
            .collect();
        let mut frames = Vec::with_capacity(error.frames.len());
        for f in &error.frames {
            frames.push(api::GameFrame {
                at: trees.locate(f.tree, f.node, f.owner_guid)?,
                tree_flag: f.tree_flag,
                state: f.state,
                stack_object: f.stack_object,
                objects: f.objects.to_vec(),
                owner_guid: f.owner_guid,
                params: f.params.clone(),
                locals: f.locals.clone(),
            });
        }
        let mut history = Vec::with_capacity(error.history.len());
        for s in &error.history {
            history.push(api::GameStep {
                at: trees.locate(s.tree, s.node, owners.get(&s.tree).copied())?,
                depth: s.depth,
                outcome: match s.outcome {
                    protocol::StepOutcome::Done => api::GameStepOutcome::Done,
                    protocol::StepOutcome::Yielded => api::GameStepOutcome::Yielded,
                    protocol::StepOutcome::Invalid => api::GameStepOutcome::Invalid,
                    protocol::StepOutcome::Error => api::GameStepOutcome::Error,
                },
                result: s.result,
            });
        }
        errors.push(api::GameError {
            seq: error.seq,
            code: error.code,
            message: crate::vm_errors::message(error.code).map(str::to_owned),
            repeats: error.repeats,
            at_ms: error.at_ms,
            game_state: error.game_state,
            in_test: error.in_test,
            thread: error.thread,
            depth: error.depth,
            iterations: error.iterations,
            temps: error.temps.to_vec(),
            frames,
            frames_truncated: error.frames_truncated,
            history,
        });
    }
    Ok(api::GameErrors {
        running: true,
        next: reply.next,
        dropped: reply.dropped,
        errors,
    })
}

/// What the index knows of one tree.
struct Tree {
    key: Option<String>,
    name: Option<String>,
    /// The 0-based line of each node in the tree's disassembled `.sasm`.
    lines: Vec<u32>,
}

/// Trees placed so far in one reply, by the group they are in and their ID.
struct Trees<'a> {
    index: &'a Index,
    groups: &'a Groups,
    found: HashMap<(Option<i64>, u16), Tree>,
    /// The group of the object definition with a GUID, if it has one loaded.
    objects: HashMap<u32, Option<i64>>,
}

impl<'a> Trees<'a> {
    fn new(index: &'a Index, groups: &'a Groups) -> Self {
        Trees {
            index,
            groups,
            found: HashMap::new(),
            objects: HashMap::new(),
        }
    }

    /// Node `node` of tree `tree`, run in the tree table of the object definition `owner`.
    fn locate(&mut self, tree: u16, node: u16, owner: Option<u32>) -> Result<api::GameLocation> {
        let (group, owner) = self.group_of(tree, owner)?;
        let info = match self.found.get(&(group, tree)) {
            Some(info) => info,
            None => {
                let info = self.read(group, tree)?;
                self.found.entry((group, tree)).or_insert(info)
            }
        };
        Ok(api::GameLocation {
            tree,
            key: info.key.clone(),
            tree_name: info.name.clone(),
            owner: owner.map(|group| format!("{group:08X}")),
            node,
            line: info.lines.get(node as usize).copied(),
        })
    }

    /// The group a tree is in, if it can be told, and the group of the object it was placed
    /// through, which a global tree doesn't need.
    fn group_of(&mut self, tree: u16, owner: Option<u32>) -> Result<(Option<i64>, Option<u32>)> {
        if (tree as u32) < 0x1000 {
            return Ok((Some(i64::from(GLOBAL_GROUP)), None));
        }
        let Some(guid) = owner else { return Ok((None, None)) };
        let object = match self.objects.get(&guid) {
            Some(&group) => group,
            None => {
                let group = self
                    .index
                    .objects_with_guid(guid)?
                    .into_iter()
                    .find_map(|key| match key.group {
                        GroupQuery::Group(group) => Some(i64::from(group)),
                        GroupQuery::Local(_) => None,
                    });
                self.objects.insert(guid, group);
                group
            }
        };
        let group = match (tree, object) {
            (_, None) => None,
            (0x1000..=0x1FFF, group) => group,
            (_, Some(group)) => self.groups.semiglobal_of(group),
        };
        Ok((group, object.and_then(|g| u32::try_from(g).ok())))
    }

    fn read(&self, group: Option<i64>, tree: u16) -> Result<Tree> {
        let Some(group) = group.and_then(|g| u32::try_from(g).ok()) else {
            return Ok(Tree {
                key: None,
                name: None,
                lines: Vec::new(),
            });
        };
        let key = KeyQuery {
            type_id: TypeId::BHAV,
            group: GroupQuery::Group(group),
            instance: u32::from(tree),
            resource: None,
        };
        let mut info = Tree {
            key: Some(key.to_string()),
            name: None,
            lines: Vec::new(),
        };
        let Some(winner) = self.index.winner_of(&key)? else {
            return Ok(info);
        };
        info.name = self.index.name_of(&key)?;
        // A tree that doesn't parse has a name, from its filename, and no lines.
        if let Ok(bhav) = Bhav::parse(&self.index.contents(&winner)?) {
            info.lines = simantics_asm::disasm::disassemble_with(u32::from(tree), &bhav, Context::empty(), false).lines;
        }
        Ok(info)
    }
}

/// The errors as text: each with its code and message, thread and repeats, its stack top first with each
/// frame's tree, node and values, the temps, and the steps that led to it.
pub fn text(errors: &api::GameErrors) -> String {
    let mut out = String::new();
    if !errors.running {
        out.push_str("No game with the debugger plugin is running.\n");
        return out;
    }
    if errors.errors.is_empty() {
        let _ = writeln!(out, "No errors; next {}.", errors.next);
        return out;
    }
    let _ = writeln!(
        out,
        "{} errors{}; next {}",
        errors.errors.len(),
        match errors.dropped {
            0 => String::new(),
            n => format!(" ({n} more not shown)"),
        },
        errors.next
    );
    for error in &errors.errors {
        let _ = write!(out, "\n#{} error {}", error.seq, error.code);
        if let Some(message) = &error.message {
            let _ = write!(out, " \"{message}\"");
        }
        let _ = write!(
            out,
            " on thread {:#x}, game state {:#x}",
            error.thread, error.game_state
        );
        if error.in_test {
            out.push_str(", in a test");
        }
        if error.repeats > 0 {
            let _ = write!(out, ", {} more times", error.repeats);
        }
        out.push('\n');
        for (i, frame) in error.frames.iter().enumerate() {
            let _ = write!(out, "  {}{}", if i == 0 { "at " } else { "in " }, place(&frame.at));
            if let Some(guid) = frame.owner_guid {
                let _ = write!(out, " of object {guid:#010x}");
            }
            out.push('\n');
            let _ = writeln!(
                out,
                "      me {} stack object {} params {} locals {}",
                frame.objects.first().copied().unwrap_or(0),
                frame.stack_object,
                values(&frame.params),
                values(&frame.locals)
            );
        }
        if error.frames_truncated {
            let _ = writeln!(out, "  … {} frames in all", error.depth);
        }
        let _ = writeln!(out, "  temps {}", values(&error.temps));
        if !error.history.is_empty() {
            let _ = writeln!(out, "  history, oldest first:");
            for step in &error.history {
                let _ = write!(
                    out,
                    "    {}{}",
                    " ".repeat(step.depth.saturating_sub(1).min(8) as usize),
                    place(&step.at)
                );
                let _ = write!(out, " {}", step_outcome(step));
                out.push('\n');
            }
        }
    }
    out
}

/// A location: `plumb:BHAV/G/I node n (line l) "name"`, or the tree's ID where the index has no
/// key. Lines print 1-based.
fn place(at: &api::GameLocation) -> String {
    let mut out = match &at.key {
        Some(key) => key.clone(),
        None => format!("tree {:#06x}", at.tree),
    };
    match at.node {
        0xFFFD => out.push_str(" returns true"),
        0xFFFE => out.push_str(" returns false"),
        node => {
            let _ = write!(out, " node {node}");
        }
    }
    if let Some(line) = at.line {
        let _ = write!(out, " (line {})", line + 1);
    }
    if let Some(name) = &at.tree_name {
        let _ = write!(out, " \"{name}\"");
    }
    out
}

fn step_outcome(step: &api::GameStep) -> String {
    let outcome = match step.outcome {
        api::GameStepOutcome::Done => "",
        api::GameStepOutcome::Yielded => "yielded",
        api::GameStepOutcome::Invalid => "invalid result",
        api::GameStepOutcome::Error => "error",
    };
    let result = match step.result {
        Some(true) => "true",
        Some(false) => "false",
        None => "",
    };
    [outcome, result]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Signed values, as the game and the assembler read them.
fn values(values: &[u16]) -> String {
    if values.is_empty() {
        return "-".to_owned();
    }
    values
        .iter()
        .map(|&v| (v as i16).to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn tools() -> Vec<Tool> {
    vec![tool(
        "game_errors",
        Http::Query,
        "The VM errors the running game has raised, newest last, from the debugger plugin: each with the stack that raised it, top frame first, as resource keys with node and line and the tree's name, each frame's params and locals, the thread's temps and the nodes the thread ran up to the error. Works while the game runs with the plugin, and says so when none does; poll with since set to the last reply's next. Same as `plumb game errors`.",
        |ws, a: api::GameErrorsRequest| Ok(text(&game_errors(ws, &mut Pipe::new(a.process), &a)?)),
    )]
}

pub(crate) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/game", get(presence_route))
        .route("/api/game/errors", get(errors_route))
}

/// The games the watcher last saw, without touching a pipe.
async fn presence_route(State(state): State<Shared>) -> Json<api::GameProcesses> {
    Json(state.ws.game_processes())
}

async fn errors_route(
    State(state): State<Shared>,
    Args(request): Args<api::GameErrorsRequest>,
) -> Result<Json<api::GameErrors>, Failure> {
    let errors = blocking(&state, move |ws| {
        game_errors(ws, &mut Pipe::new(request.process), &request)
    })
    .await?;
    Ok(Json(errors))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use plumb_core::ResourceKey;
    use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
    use plumb_core::hash::group_hash;
    use plumb_db::scan::{Found, Role as ScanRole};
    use plumb_debugger_protocol::{ErrorSnapshot, FrameSnapshot, Step, StepOutcome};
    use simantics_asm::forms;

    use super::*;

    const OBJECT: u32 = 0x7F00_0001;
    const GUID: u32 = 0xAABB_CCDD;
    const GLOBAL: u32 = GLOBAL_GROUP;

    fn bhav(instance: u32, name: &str, body: &str) -> Vec<u8> {
        let src = format!("bhav 0x{instance:04X} \"{name}\" {{\n{body}\n}}");
        simantics_asm::assemble(&src).unwrap().remove(0).bhav.to_bytes()
    }

    /// An index of an object with a private tree, a semi-global library with one tree, and a
    /// global tree; the trees have three nodes each.
    fn index(name: &str) -> (Index, u32, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("plumb-server-game-{name}-{}", std::process::id()));
        let semiglobal = group_hash(b"Thing Globals");
        let key = |type_id, group, instance| ResourceKey::new(type_id, group, instance, 0);
        let (objd, _) = forms::objd::from_toml("name = \"Thing - Main\"\nguid = 0xAABBCCDD\n").unwrap();
        let three = "    temp[0] = 1\n    temp[1] = 9\n    temp[2] = 3 -> true";
        let path = dir.join("game/objects.package");
        let mut writer = PackageWriter::new(IndexFormat::Long);
        for (key, data) in [
            (key(TypeId::OBJD, OBJECT, 0x41A7), objd),
            (
                key(TypeId::GLOB, OBJECT, 0x1),
                plumb_resources::Glob {
                    filename: [0; 64],
                    name: plumb_resources::glob::GlobName::Pascal {
                        name: b"Thing Globals".to_vec(),
                        filler_len: 0,
                    },
                }
                .to_bytes(),
            ),
            (key(TypeId::BHAV, OBJECT, 0x1001), bhav(0x1001, "Private Use", three)),
            (key(TypeId::BHAV, semiglobal, 0x2000), bhav(0x2000, "Shared Use", three)),
            (key(TypeId::BHAV, GLOBAL, 0x0F21), bhav(0x0F21, "Global Use", three)),
        ] {
            writer.add(key, &data, Compression::None).unwrap();
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, writer.write().unwrap()).unwrap();
        let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
        index
            .update(&[Found {
                path: path.clone(),
                pack: "Base",
                pack_order: 0,
                rel: "Res/Objects/objects.package".to_owned(),
                role: ScanRole::Live,
                position: Some(0),
            }])
            .unwrap();
        index.derive(&[11]).unwrap();
        (index, semiglobal, dir)
    }

    fn frame(tree: u16, node: u16, owner_guid: Option<u32>) -> FrameSnapshot {
        FrameSnapshot {
            tree,
            tree_flag: false,
            node,
            state: 0,
            stack_object: 0,
            objects: [145, 145, 4],
            owner_guid,
            params: vec![11, 22],
            locals: vec![3, 0xFFFF],
        }
    }

    fn step(tree: u16, node: u16, outcome: StepOutcome, result: Option<bool>) -> Step {
        Step {
            tree,
            node,
            depth: 2,
            outcome,
            result,
        }
    }

    fn reply(frames: Vec<FrameSnapshot>, history: Vec<Step>) -> ErrorsReply {
        ErrorsReply {
            next: 5,
            dropped: 1,
            errors: vec![ErrorSnapshot {
                seq: 4,
                code: 38,
                repeats: 2,
                at_ms: 0,
                game_state: 3,
                in_test: true,
                thread: 0x1d0d_a008,
                depth: frames.len() as u32 + 1,
                iterations: 7,
                temps: [7, 9, 0, 0, 0, 0, 0, 0],
                frames,
                frames_truncated: true,
                history,
            }],
        }
    }

    /// The lines of the tree's nodes in its disassembly, computed apart from `resolve`.
    fn lines_of(index: &Index, group: u32, instance: u32) -> Vec<u32> {
        let key = KeyQuery {
            type_id: TypeId::BHAV,
            group: GroupQuery::Group(group),
            instance,
            resource: None,
        };
        let winner = index.winner_of(&key).unwrap().unwrap();
        let bhav = Bhav::parse(&index.contents(&winner).unwrap()).unwrap();
        simantics_asm::disasm::disassemble_with(instance, &bhav, Context::empty(), false).lines
    }

    fn cleanup(dir: &Path) {
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn frames_and_steps_are_placed_by_scope() {
        let (index, semiglobal, dir) = index("scopes");
        let groups = index.groups().unwrap();
        let frames = vec![
            frame(0x1001, 2, Some(GUID)),
            frame(0x2000, 1, Some(GUID)),
            frame(0x0F21, 0xFFFD, None),
        ];
        // The private tree's steps are placed through the frame of the same tree; the other
        // private tree has no frame, so no group.
        let history = vec![
            step(0x0F21, 0, StepOutcome::Done, Some(true)),
            step(0x1001, 1, StepOutcome::Done, None),
            step(0x1002, 0, StepOutcome::Yielded, None),
            step(0x1001, 2, StepOutcome::Error, None),
        ];
        let placed = resolve(&index, &groups, reply(frames, history)).unwrap();
        assert_eq!((placed.next, placed.dropped), (5, 1));
        let error = &placed.errors[0];
        assert_eq!((error.seq, error.code, error.repeats), (4, 38, 2));

        let private = &error.frames[0].at;
        assert_eq!(private.key.as_deref(), Some("plumb:BHAV/7F000001/1001"));
        assert_eq!(private.tree_name.as_deref(), Some("Private Use"));
        assert_eq!(private.node, 2);
        let lines = lines_of(&index, OBJECT, 0x1001);
        assert_eq!(private.line, Some(lines[2]));
        assert!(lines[2] > lines[1] && lines[1] > lines[0], "{lines:?}");

        let shared = &error.frames[1].at;
        assert_eq!(shared.key, Some(format!("plumb:BHAV/{semiglobal:08X}/2000")));
        assert_eq!(shared.tree_name.as_deref(), Some("Shared Use"));
        assert_eq!(shared.line, Some(lines_of(&index, semiglobal, 0x2000)[1]));

        let global = &error.frames[2].at;
        assert_eq!(global.key.as_deref(), Some("plumb:BHAV/7FD46CD0/F21"));
        assert_eq!(global.tree_name.as_deref(), Some("Global Use"));
        // An exit isn't a node with a line.
        assert_eq!((global.node, global.line), (0xFFFD, None));
        // The owner is the object's group, for private and semi-global trees alike; a global
        // tree takes none.
        assert_eq!(private.owner.as_deref(), Some("7F000001"));
        assert_eq!(shared.owner.as_deref(), Some("7F000001"));
        assert_eq!(global.owner, None);
        assert_eq!(error.history[1].at.owner.as_deref(), Some("7F000001"));
        assert_eq!(error.history[2].at.owner, None);
        assert_eq!(error.frames[0].owner_guid, Some(GUID));
        assert_eq!(error.frames[0].objects, [145, 145, 4]);
        assert_eq!(error.frames[0].params, [11, 22]);
        assert_eq!(error.frames[0].locals, [3, 0xFFFF]);
        assert_eq!(error.temps, [7, 9, 0, 0, 0, 0, 0, 0]);
        assert!(error.frames_truncated && error.in_test);

        let steps: Vec<(Option<&str>, u16, Option<u32>, api::GameStepOutcome)> = error
            .history
            .iter()
            .map(|s| (s.at.key.as_deref(), s.at.node, s.at.line, s.outcome))
            .collect();
        let global_lines = lines_of(&index, GLOBAL, 0x0F21);
        assert_eq!(
            steps,
            [
                (
                    Some("plumb:BHAV/7FD46CD0/F21"),
                    0,
                    Some(global_lines[0]),
                    api::GameStepOutcome::Done
                ),
                (
                    Some("plumb:BHAV/7F000001/1001"),
                    1,
                    Some(lines[1]),
                    api::GameStepOutcome::Done
                ),
                (None, 0, None, api::GameStepOutcome::Yielded),
                (
                    Some("plumb:BHAV/7F000001/1001"),
                    2,
                    Some(lines[2]),
                    api::GameStepOutcome::Error
                ),
            ]
        );
        assert_eq!(error.history[0].result, Some(true));
        cleanup(&dir);
    }

    #[test]
    fn trees_the_index_lacks_keep_their_place() {
        let (index, _, dir) = index("missing");
        let groups = index.groups().unwrap();
        let frames = vec![
            // A global tree no loaded package has: the key stays, the name and line do not.
            frame(0x0123, 4, None),
            // A private tree of an object that is not loaded: no group, so no key.
            frame(0x1001, 0, Some(0x1234_5678)),
            // A private tree with no owner at all.
            frame(0x1003, 0, None),
            // A private tree its object does not have.
            frame(0x1003, 0, Some(GUID)),
        ];
        let placed = resolve(&index, &groups, reply(frames, Vec::new())).unwrap();
        let at: Vec<_> = placed.errors[0]
            .frames
            .iter()
            .map(|f| (f.at.key.as_deref(), f.at.tree_name.as_deref(), f.at.line))
            .collect();
        assert_eq!(
            at,
            [
                (Some("plumb:BHAV/7FD46CD0/123"), None, None),
                (None, None, None),
                (None, None, None),
                (Some("plumb:BHAV/7F000001/1003"), None, None),
            ]
        );
        cleanup(&dir);
    }

    #[test]
    fn the_text_lists_the_stack_then_the_history() {
        let (index, _, dir) = index("text");
        let groups = index.groups().unwrap();
        let frames = vec![frame(0x1001, 2, Some(GUID)), frame(0x0F21, 0xFFFE, None)];
        let history = vec![
            step(0x0F21, 0, StepOutcome::Done, Some(false)),
            step(0x1001, 2, StepOutcome::Error, None),
        ];
        let placed = resolve(&index, &groups, reply(frames, history)).unwrap();
        let line = lines_of(&index, OBJECT, 0x1001)[2] + 1;
        let first = lines_of(&index, GLOBAL, 0x0F21)[0] + 1;
        let expected = format!(
            "1 errors (1 more not shown); next 5

#4 error 38 \"Divide by zero.\" on thread 0x1d0da008, game state 0x3, in a test, 2 more times
  at plumb:BHAV/7F000001/1001 node 2 (line {line}) \"Private Use\" of object 0xaabbccdd
      me 145 stack object 0 params 11 22 locals 3 -1
  in plumb:BHAV/7FD46CD0/F21 returns false \"Global Use\"
      me 145 stack object 0 params 11 22 locals 3 -1
  … 3 frames in all
  temps 7 9 0 0 0 0 0 0
  history, oldest first:
     plumb:BHAV/7FD46CD0/F21 node 0 (line {first}) \"Global Use\" false
     plumb:BHAV/7F000001/1001 node 2 (line {line}) \"Private Use\" error
"
        );
        assert_eq!(text(&placed), expected);
        assert_eq!(placed.errors[0].message.as_deref(), Some("Divide by zero."));
        let none = api::GameErrors {
            running: true,
            next: 3,
            dropped: 0,
            errors: Vec::new(),
        };
        assert_eq!(text(&none), "No errors; next 3.\n");
        assert_eq!(text(&no_game()), "No game with the debugger plugin is running.\n");
        cleanup(&dir);
    }

    #[test]
    fn the_request_reaches_the_source_with_its_defaults() {
        struct Check(ErrorsRequest);
        impl ErrorSource for Check {
            fn errors(&mut self, request: &ErrorsRequest) -> Result<ErrorsReply> {
                assert_eq!(*request, self.0);
                Ok(ErrorsReply {
                    next: 0,
                    errors: Vec::new(),
                    dropped: 0,
                })
            }
        }
        let request: api::GameErrorsRequest = serde_json::from_str("{}").unwrap();
        let sent = ErrorsRequest {
            since: 0,
            limit: 8,
            history: 32,
        };
        fetch(&mut Check(sent), &request).unwrap();
        let request: api::GameErrorsRequest = serde_json::from_str("{\"since\":7,\"limit\":2,\"history\":0}").unwrap();
        let sent = ErrorsRequest {
            since: 7,
            limit: 2,
            history: 0,
        };
        fetch(&mut Check(sent), &request).unwrap();
    }

    #[test]
    fn no_game_is_an_answer_and_other_failures_are_errors() {
        struct Fails(Option<protocol::Error>);
        impl ErrorSource for Fails {
            fn errors(&mut self, _: &ErrorsRequest) -> Result<ErrorsReply> {
                Err(self.0.take().unwrap().into())
            }
        }
        let request: api::GameErrorsRequest = serde_json::from_str("{}").unwrap();
        assert!(
            fetch(&mut Fails(Some(protocol::Error::NoGame)), &request)
                .unwrap()
                .is_none()
        );
        assert!(
            fetch(&mut Fails(Some(protocol::Error::NoSuchGame(7))), &request)
                .unwrap()
                .is_none()
        );
        let refused = fetch(&mut Fails(Some(protocol::Error::Closed)), &request).unwrap_err();
        assert!(
            format!("{refused:#}").contains("closed the control channel"),
            "{refused:#}"
        );
    }

    #[test]
    fn processes_are_read_from_pipe_names() {
        let names: Vec<String> = ["plumb-game-300", "plumb-game-42", "plumb-game-x", "plumb-other-9"]
            .map(str::to_owned)
            .into();
        assert_eq!(processes(&names), [42, 300]);
        assert!(processes(&[]).is_empty());
    }
}
