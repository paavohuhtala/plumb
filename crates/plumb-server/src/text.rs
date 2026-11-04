//! The text forms of query results, printed by the CLI and returned by MCP tools.

use std::fmt::Write as _;

use plumb_api as api;

fn short(hash: &Option<String>) -> &str {
    match hash {
        Some(h) => &h[..8],
        None => "unreadable",
    }
}

fn resource_note(resource: u32) -> String {
    match resource {
        0 => String::new(),
        r => format!(" resource {r:08X}"),
    }
}

fn changes(out: &mut String, changes: &api::Changes) {
    match changes {
        api::Changes::Fields { fields, more } => {
            let value = |v: &Option<String>| v.clone().unwrap_or_else(|| "–".to_owned());
            for c in fields {
                let _ = writeln!(out, "      {} {} → {}", c.path, value(&c.old), value(&c.new));
            }
            if *more > 0 {
                let _ = writeln!(out, "      … and {more} more fields");
            }
        }
        api::Changes::None => out.push_str("      (no fields to compare)\n"),
    }
}

pub fn overrides(stack: &api::OverrideStack) -> String {
    let mut out = String::new();
    if stack.copies.is_empty() {
        out.push_str("no live copy\n");
    }
    for (i, c) in stack.copies.iter().enumerate() {
        let wins = if i == 0 { "wins " } else { "     " };
        let place = match c.layer {
            api::Layer::Game => format!("{} {}", c.pack, c.rel),
            api::Layer::User => c.rel.clone(),
        };
        let note = if c.same_as_beneath {
            "  same as the copy beneath"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "{wins}{place} [{}]{}{note}",
            short(&c.hash),
            resource_note(c.resource)
        );
        if let Some(c) = &c.changes {
            changes(&mut out, c);
        }
    }
    if stack.others > 0 {
        let _ = writeln!(
            out,
            "{} more copies outside the load order (pack history, locale, save data): plumb history",
            stack.others
        );
    }
    out
}

pub fn history(history: &api::History) -> String {
    let mut out = String::new();
    if history.files.is_empty() {
        out.push_str("no pack history: no older pack's copy of a newest-pack-only folder has it\n");
    }
    for file in &history.files {
        let _ = writeln!(out, "{}{}", file.rel, resource_note(file.resource));
        for v in &file.versions {
            let packs = match v.packs.as_slice() {
                [one] => one.clone(),
                [first, .., last] => format!("{first}–{last}"),
                [] => continue,
            };
            let what = match &v.hash {
                Some(_) => short(&v.hash),
                None => "absent",
            };
            let _ = writeln!(out, "  {packs:<10} {what}");
            if let Some(c) = &v.changes {
                changes(&mut out, c);
            }
        }
    }
    out
}
