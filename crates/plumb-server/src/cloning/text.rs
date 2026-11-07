//! The text of cloning answers, as `plumb resource lineage`, the clone, fork and revert commands
//! and the MCP tools print them.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use plumb_api as api;

/// A plan shows its files' contents up to this many files, and their paths beyond.
const MAX_SHOWN: usize = 12;

/// A shown file is cut after this many lines.
const MAX_LINES: usize = 20;

/// A group folder's lineage: its base, tiles and library, the forked and added parts one by one
/// and the inherited ones by type.
pub fn lineage(l: &api::Lineage) -> String {
    let mut out = String::new();
    let base = match l.base_kind {
        api::BaseKind::Object => format!("object 0x{:08X}", l.base),
        api::BaseKind::Group => format!("group 0x{:08X}", l.base),
    };
    let kind = if l.is_override { "overrides" } else { "clones" };
    let _ = writeln!(
        out,
        "{} in {} {kind} the game's {base} (group 0x{:08X}), group 0x{:08X}",
        l.folder, l.root, l.base_group, l.group
    );
    for t in &l.tiles {
        match (t.guid, &t.name) {
            (Some(guid), Some(name)) => {
                let _ = writeln!(
                    out,
                    "OBJD 0x{:04X} {} 0x{:08X} -> 0x{guid:08X} {name}",
                    t.instance, t.base_name, t.base_guid
                );
            }
            _ => {
                let _ = writeln!(
                    out,
                    "OBJD 0x{:04X} {} 0x{:08X}, inherited",
                    t.instance, t.base_name, t.base_guid
                );
            }
        }
    }
    if let Some(library) = &l.library {
        let _ = writeln!(
            out,
            "library {} (group 0x{:08X})",
            library.name.as_deref().unwrap_or("unnamed"),
            library.group
        );
    }
    let _ = writeln!(
        out,
        "{} inherited, {} forked, {} added, {} moved in the base{}",
        l.inherited,
        l.forked,
        l.added,
        l.drifted,
        if l.builds {
            ""
        } else {
            "; the tree doesn't build, so its trees and tables are missing"
        }
    );
    for p in l.parts.iter().filter(|p| p.status != api::PartStatus::Inherited) {
        let mut notes = Vec::new();
        if p.drift {
            notes.push("base changed");
        }
        if p.same {
            notes.push("same as the base");
        }
        let notes = if notes.is_empty() {
            String::new()
        } else {
            format!("  ({})", notes.join(", "))
        };
        let _ = write!(out, "{:<8} {}  {}", p.status, p.key, p.file.as_deref().unwrap_or(""));
        if let (Some(base), Some(hash)) = (&p.base_key, &p.base_hash) {
            let _ = write!(out, "  base {base} {}", &hash[..8]);
        }
        if let Some(fork) = &p.fork_hash {
            let _ = write!(out, "  fork {}", &fork[..8]);
        }
        let _ = writeln!(out, "{notes}");
    }
    let mut inherited: BTreeMap<&str, u32> = BTreeMap::new();
    for p in l.parts.iter().filter(|p| p.status == api::PartStatus::Inherited) {
        *inherited.entry(p.key.split('/').next().unwrap_or("")).or_default() += 1;
    }
    if !inherited.is_empty() {
        let list: Vec<String> = inherited.iter().map(|(t, n)| format!("{t} {n}")).collect();
        let _ = writeln!(out, "inherited: {}", list.join(", "));
    }
    if !l.base_guid_refs.is_empty() {
        let _ = writeln!(out, "naming the base's GUID, which still means the base:");
        for r in &l.base_guid_refs {
            let _ = writeln!(
                out,
                "  {} node {} names 0x{:08X}{}",
                r.key,
                r.node,
                r.guid,
                if r.file.is_some() { "" } else { " (inherited)" }
            );
        }
    }
    for d in &l.diagnostics {
        let _ = writeln!(out, "warning: {}: {}", d.file, d.message);
    }
    out
}

/// A clone: its tiles with their GUIDs, then its files.
pub fn clone_plan(p: &api::ClonePlan) -> String {
    let mut out = String::new();
    for t in &p.tiles {
        let _ = writeln!(
            out,
            "OBJD 0x{:04X} 0x{:08X} -> 0x{:08X} {}",
            t.instance, t.base_guid, t.guid, t.name
        );
    }
    let verb = if p.applied { "cloned" } else { "would clone" };
    let _ = writeln!(
        out,
        "{verb} group 0x{:08X} into {}: {} files, {} resources inherited, {} colour options",
        p.base_group,
        p.root,
        p.files.len(),
        p.inherited,
        p.recolors
    );
    files(&mut out, &p.files, !p.applied);
    for d in &p.diagnostics {
        let _ = writeln!(out, "warning: {}: {}", d.file, d.message);
    }
    out
}

/// A fork (`verb` "fork") or a revert, with its files.
pub fn plan(p: &api::Plan, verb: &str) -> String {
    let mut out = String::new();
    if p.files.is_empty() {
        let _ = writeln!(out, "nothing to {verb}");
        return out;
    }
    let done = match (verb, p.applied) {
        ("fork", true) => "forked",
        ("fork", false) => "would fork",
        (_, true) => "reverted",
        (_, false) => "would revert",
    };
    for part in &p.parts {
        let _ = writeln!(out, "{done} {part}");
    }
    files(&mut out, &p.files, !p.applied);
    for d in &p.diagnostics {
        let _ = writeln!(out, "warning: {}: {}", d.file, d.message);
    }
    out
}

/// A plan's files: `write` or `delete` each, and for a dry run what they hold or change.
fn files(out: &mut String, files: &[api::FileChange], show: bool) {
    let verbs = |action| match (action, show) {
        (api::FileAction::Create, true) => "create",
        (api::FileAction::Create, false) => "wrote",
        (api::FileAction::Replace, true) => "replace",
        (api::FileAction::Replace, false) => "replaced",
        (api::FileAction::Delete, true) => "delete",
        (api::FileAction::Delete, false) => "deleted",
    };
    let show_all = show && files.len() <= MAX_SHOWN;
    for f in files {
        match f.action {
            api::FileAction::Delete => {
                let _ = writeln!(out, "{} {}", verbs(f.action), f.path);
            }
            _ => {
                let _ = writeln!(out, "{} {} ({} bytes)", verbs(f.action), f.path, f.bytes);
            }
        }
        if !show_all {
            continue;
        }
        let shown = match f.action {
            api::FileAction::Replace => f.diff.as_deref(),
            api::FileAction::Create => f.text.as_deref(),
            api::FileAction::Delete => None,
        };
        let lines: Vec<&str> = shown.into_iter().flat_map(str::lines).collect();
        for line in lines.iter().take(MAX_LINES) {
            let _ = writeln!(out, "    {line}");
        }
        if lines.len() > MAX_LINES {
            let _ = writeln!(out, "    … {} more lines", lines.len() - MAX_LINES);
        }
    }
}
