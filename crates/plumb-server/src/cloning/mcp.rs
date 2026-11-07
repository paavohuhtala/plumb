//! The cloning tools of the MCP server: the read tool `lineage`, with its `plumb resource`
//! command, and the write tools `clone`, `fork` and `revert`, which are the `plumb` commands of
//! the same names and take `dry_run` to plan the files without writing them.

use plumb_api::{CloneRequest, ForkRequest, LineageRequest, RevertRequest};

use super::{Env, text};
use crate::mcp::{Http, Tool, tool};

pub(crate) fn tools() -> Vec<Tool> {
    vec![
        tool(
            "lineage",
            Http::Query,
            "What a group folder of a source tree that inherits (a clone, or an override of a game group) inherits, forks and adds: its base, tiles with the clone's GUIDs, library, each forked and added part with the base's key and content hashes and whether the base's copy has changed since the fork, the inherited parts by type, and trees naming the base's GUID. Same as `plumb resource lineage`.",
            |ws, a: LineageRequest| super::lineage(&Env::daemon(&ws.setup), &a).map(|l| text::lineage(&l)),
        ),
        tool(
            "clone",
            Http::Json,
            "Clones a game object into a new source tree: a new object with its own GUIDs and name that inherits everything else from its base until a part is forked. With dry_run, lists the files without writing them. Same as `plumb clone`.",
            |ws, a: CloneRequest| super::plan_clone(&Env::daemon(&ws.setup), &a).map(|p| text::clone_plan(&p)),
        ),
        tool(
            "fork",
            Http::Json,
            "Forks inherited parts of a clone or override into files of its folder (TYPE/INSTANCE, a tree's name, or all), or in a source tree's root forks the game's resources by full key (BHAV/7FD46CD0/105) into folders that override their groups. With dry_run, lists the files without writing them. Same as `plumb fork`.",
            |ws, a: ForkRequest| super::plan_fork(&Env::daemon(&ws.setup), &a).map(|p| text::plan(&p, "fork")),
        ),
        tool(
            "revert",
            Http::Json,
            "Drops a source tree's copy of files or parts: a fork inherits again, an extracted override gets the game's copy back. With dry_run, lists the files without deleting them. Same as `plumb revert`.",
            |ws, a: RevertRequest| super::plan_revert(&Env::daemon(&ws.setup), &a).map(|p| text::plan(&p, "revert")),
        ),
    ]
}
