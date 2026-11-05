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
            "{} more copies outside the load order (pack history, locale, save data): plumb resource history",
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

fn named(n: &api::Named) -> String {
    match &n.name {
        Some(name) => format!("{} \"{name}\"", n.key),
        None => n.key.clone(),
    }
}

fn site(via: &str, site: u32) -> String {
    match via {
        "call" | "const" | "strings" | "object" => format!("node {site}"),
        "action" | "guard" => format!("interaction {site}"),
        "hook" | "hook guard" => format!("hook {site}"),
        _ => String::new(),
    }
}

pub fn references(refs: &api::References) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}",
        named(&api::Named {
            key: refs.key.clone(),
            name: refs.name.clone()
        })
    );
    out.push_str("Refers to:\n");
    if refs.outgoing.is_empty() {
        out.push_str("  nothing\n");
    }
    for r in &refs.outgoing {
        let sub = r.sub.map(|s| format!("[{s}]")).unwrap_or_default();
        let what = match r.scope.as_str() {
            "guid" => format!("object 0x{:08X}", r.instance),
            scope => format!("{} {scope} 0x{:04X}{sub}", r.type_name, r.instance),
        };
        let target = if r.depends_on_object {
            "the running object's".to_owned()
        } else if r.targets.is_empty() {
            "not loaded".to_owned()
        } else {
            r.targets.iter().map(named).collect::<Vec<_>>().join(", ")
        };
        let at = match r.via.as_str() {
            "interactions" | "catalog" | "slots" => r.via.clone(),
            via => format!("{} {via}", site(via, r.site)),
        };
        let _ = writeln!(out, "  {at:<16} {what} → {target}");
    }
    let total = refs.incoming.len() + refs.more_incoming as usize;
    let _ = writeln!(out, "Referred to by {total}:");
    for r in &refs.incoming {
        let place = match r.layer {
            api::Layer::Game => format!("{} {}", r.pack, r.rel),
            api::Layer::User => r.rel.clone(),
        };
        let sub = r.sub.map(|s| format!(" [{s}]")).unwrap_or_default();
        let _ = writeln!(
            out,
            "  {} {} {}{sub}  ({place})",
            named(&api::Named {
                key: r.key.clone(),
                name: r.name.clone()
            }),
            site(&r.via, r.site),
            r.via
        );
    }
    if refs.more_incoming > 0 {
        let _ = writeln!(out, "  … and {} more", refs.more_incoming);
    }
    out
}

pub fn search(hits: &[api::SearchHit]) -> String {
    let mut out = String::new();
    if hits.is_empty() {
        out.push_str("nothing found\n");
    }
    for h in hits {
        let place = match h.layer {
            api::Layer::Game => format!("{} {}", h.pack, h.rel),
            api::Layer::User => h.rel.clone(),
        };
        let index = h.index.map(|i| format!("[{i}] ")).unwrap_or_default();
        let text: String = h.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text: String = if text.chars().count() > 100 {
            text.chars().take(100).chain(['…']).collect()
        } else {
            text
        };
        let _ = writeln!(out, "{:<10} {} {index}\"{text}\"  ({place})", h.kind, h.key);
    }
    out
}

pub fn resource_text(r: &api::ResourceText) -> String {
    let mut out = format!("{} ({})\n{}\n\n", r.key, r.package, r.path);
    match &r.text {
        Some(text) => out.push_str(text),
        None => {
            let _ = writeln!(out, "raw, {} bytes", r.size);
            if let Some(note) = &r.note {
                let _ = writeln!(out, "{note}");
            }
        }
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}
