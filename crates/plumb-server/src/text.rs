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

/// What a model request resolved to: the shapes, subsets, materials and textures of the glTF.
pub fn model(info: &api::ModelInfo) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{} ({})", info.model, info.cres);
    let models: Vec<_> = info.models.iter().enumerate().filter(|(_, m)| !m.is_empty()).collect();
    if !models.is_empty() {
        let names: Vec<_> = models.iter().map(|(i, m)| format!("{i} {m}")).collect();
        let _ = writeln!(out, "model names: {} (drawing {})", names.join(", "), info.model_index);
    }
    let _ = writeln!(out, "lod {}", info.lod);
    if let Some(colour) = &info.colour {
        let _ = writeln!(out, "colour option {colour}");
    }
    if !info.borrowed.is_empty() {
        let _ = writeln!(out, "borrows materials of {}", info.borrowed.join(", "));
    }
    let _ = writeln!(
        out,
        "{} nodes, {} bytes of glTF, etag {}",
        info.nodes,
        info.glb_bytes,
        &info.etag[..8]
    );
    for s in &info.shapes {
        let _ = writeln!(out, "\nnode {}: {}, {}, {}", s.node, s.shpe, s.gmnd, s.gmdc);
        for g in &s.subsets {
            let mut flags = Vec::new();
            if g.shadow {
                flags.push("shadow");
            }
            if g.hidden {
                flags.push("hidden");
            }
            if let Some(h) = g.helper.as_deref().filter(|h| *h != "null") {
                flags.push(h);
            }
            if g.recoloured {
                flags.push("recoloured");
            }
            let flags = if flags.is_empty() {
                String::new()
            } else {
                format!(" [{}]", flags.join(", "))
            };
            let material = match &g.txmt {
                Some(key) => format!("{} {} ({key})", g.kind, g.material),
                None if g.material.is_empty() => "no material".to_owned(),
                None => format!("{} (not loaded)", g.material),
            };
            let _ = writeln!(
                out,
                "  {}: {} vertices, {} triangles, {material}{flags}",
                g.name, g.vertices, g.triangles
            );
            for t in &g.textures {
                match &t.key {
                    Some(key) => {
                        let _ = writeln!(out, "    {} {key}", t.property);
                    }
                    None => {
                        let _ = writeln!(out, "    {} {} (not loaded)", t.property, t.name);
                    }
                }
            }
        }
    }
    out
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
    let script = stack.key.starts_with("plumb:OLUA/") || stack.key.starts_with("plumb:GLUA/");
    if script && stack.copies.iter().any(|c| c.layer == api::Layer::User) {
        let _ = writeln!(out, "{}", crate::lua::NO_EFFECT_NOTE);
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
        "call" | "const" | "strings" | "object" | "lua" | "lua inline" | "script" => format!("node {site}"),
        "global" | "slot" => format!("function {site}"),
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
    if let Some(note) = &refs.note {
        let _ = writeln!(out, "{note}");
    }
    out.push_str("Refers to:\n");
    if refs.outgoing.is_empty() {
        out.push_str("  nothing\n");
    }
    for r in &refs.outgoing {
        let sub = r.sub.map(|s| format!("[{s}]")).unwrap_or_default();
        let symbol = r.symbol.as_deref().unwrap_or_default();
        let what = match (r.scope, r.via.as_str()) {
            (api::Scope::Guid, _) => format!("object 0x{:08X}", r.instance),
            (api::Scope::Name, "slot") => format!("{symbol} slot {}", r.sub.unwrap_or(0)),
            (api::Scope::Name, "call") => format!("engine {symbol}"),
            (api::Scope::Name, _) => symbol.to_owned(),
            (scope, _) => {
                let symbol = if symbol.is_empty() {
                    String::new()
                } else {
                    format!(" ({symbol})")
                };
                format!("{} {scope} 0x{:04X}{sub}{symbol}", r.type_name, r.instance)
            }
        };
        let at = match r.via.as_str() {
            "interactions" | "catalog" | "slots" => r.via.clone(),
            "call" if r.scope == api::Scope::Name => format!("function {} call", r.site),
            via => format!("{} {via}", site(via, r.site)),
        };
        // An engine function or a slot is no resource to load.
        if r.scope == api::Scope::Name && matches!(r.via.as_str(), "call" | "slot") {
            let _ = writeln!(out, "  {at:<16} {what}");
            continue;
        }
        let target = if r.depends_on_object {
            "the running object's".to_owned()
        } else if r.targets.is_empty() {
            "not loaded".to_owned()
        } else {
            r.targets.iter().map(named).collect::<Vec<_>>().join(", ")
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
        let symbol = r.symbol.as_ref().map(|s| format!(" {s}")).unwrap_or_default();
        let _ = writeln!(
            out,
            "  {} {} {}{symbol}{sub}  ({place})",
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
        if h.kind == api::SearchKind::Lua {
            let _ = writeln!(out, "{:<10} {} {text}", h.kind, h.key);
            continue;
        }
        let _ = writeln!(out, "{:<10} {} {index}\"{text}\"  ({place})", h.kind, h.key);
    }
    out
}

/// A page of the search hits of one kind, with a note when more follow.
pub fn search_page(page: &api::SearchPage) -> String {
    let mut out = search(&page.hits);
    if page.has_more {
        let next = page.offset as usize + page.hits.len();
        let _ = writeln!(out, "… more from offset {next}");
    }
    out
}

/// The libraries with their URIs, tree counts and users.
pub fn libraries(libraries: &[api::LibrarySummary]) -> String {
    let width = libraries.iter().map(|l| l.key.len()).max().unwrap_or(0);
    let mut out = String::new();
    for l in libraries {
        let name = match (&l.name, l.global) {
            (Some(name), _) => name.as_str(),
            (None, true) => "global",
            (None, false) => "unnamed library",
        };
        let _ = writeln!(
            out,
            "{:<width$}  {:>5} trees  {:>5} objects  {name}",
            l.key, l.trees, l.users
        );
    }
    out
}

pub fn resource_text(r: &api::ResourceText) -> String {
    let mut out = format!("{} ({})\n{}\n\n", r.key, r.package, r.path);
    match &r.text {
        Some(text) => {
            // A raw resource with text has a read-only view; the note says what it is.
            if r.form == api::ResourceForm::Raw
                && let Some(note) = &r.note
            {
                let _ = writeln!(out, "{note}\n");
            }
            out.push_str(text);
        }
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

/// A tree's source, with its diagnostics as a trailer.
pub fn source(s: &api::Source) -> String {
    let owner = match &s.owner {
        Some(o) => format!("owner {o}"),
        None => "all users".to_owned(),
    };
    let mut out = format!("{} ({}, {} {owner})\n\n{}", s.key, s.origin, s.syntax, s.text);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    if let Some(partial) = &s.partial {
        let _ = writeln!(out, "\npartial: {partial}");
    }
    if !s.diagnostics.is_empty() {
        out.push('\n');
        for d in &s.diagnostics {
            let _ = writeln!(out, "{} {}: {}", d.severity, d.code, d.message);
        }
    }
    out
}

fn place(layer: api::Layer, pack: &str, package: &str) -> String {
    let file = package.rsplit('/').next().unwrap_or(package);
    match layer {
        api::Layer::Game => format!("{pack} {file}"),
        api::Layer::User => format!("user content {file}"),
    }
}

fn link(l: &api::TreeLink) -> String {
    match &l.tree {
        Some(t) => named(t),
        None => format!("0x{:04X} (not loaded)", l.instance),
    }
}

fn library(l: &api::Library) -> String {
    let name = l.name.as_deref().unwrap_or("unnamed library");
    format!(
        "{name} plumb:library/{}, {} trees, used by {} groups",
        l.group, l.trees, l.users
    )
}

fn count(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn tables(out: &mut String, title: &str, tables: &[api::Table], one: &str, many: &str) {
    if tables.is_empty() {
        return;
    }
    let _ = writeln!(out, "{title} ({}):", tables.len());
    for t in tables {
        let name = t.name.as_ref().map(|n| format!(" \"{n}\"")).unwrap_or_default();
        let _ = writeln!(out, "  {}{name}, {}", t.key, count(t.count, one, many));
    }
}

pub fn object(o: &api::Object) -> String {
    let mut out = String::new();
    let title = o.name.as_deref().unwrap_or(&o.definition);
    let _ = writeln!(out, "{title}  {}", o.uri);
    let _ = writeln!(
        out,
        "{} \"{}\"  ({})",
        o.key,
        o.definition,
        place(o.layer, &o.pack, &o.package)
    );
    let _ = writeln!(
        out,
        "§{}, {}, GUID 0x{:08X}, group {}",
        o.price, o.category, o.guid, o.group
    );
    if !o.ratings.is_empty() {
        let ratings: Vec<String> = o.ratings.iter().map(|r| format!("{} {:+}", r.need, r.value)).collect();
        let _ = writeln!(out, "Ratings: {}", ratings.join(", "));
    }
    if let Some(d) = &o.description {
        let _ = writeln!(out, "{}", d.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    if let Some(l) = &o.library {
        let _ = writeln!(out, "Library: {}", library(l));
    }
    if let Some(by) = &o.shadowed_by {
        let _ = writeln!(out, "Not used: {} has the same GUID and loads later", named(by));
    }
    for (title, list) in [
        ("Tiles", &o.tiles),
        ("Other objects in the group", &o.others),
        ("Hides, with the same GUID", &o.shadows),
    ] {
        if !list.is_empty() {
            let _ = writeln!(
                out,
                "{title}: {}",
                list.iter().map(named).collect::<Vec<_>>().join(", ")
            );
        }
    }
    if !o.interactions.is_empty() {
        let _ = writeln!(out, "Interactions ({}):", o.interactions.len());
        for it in &o.interactions {
            let menu = it.menu.as_deref().unwrap_or("(no menu text)");
            let guard = it
                .guard
                .as_ref()
                .map(|g| format!(", guard {}", link(g)))
                .unwrap_or_default();
            let _ = writeln!(out, "  {:>2} {menu}: {}{guard}", it.index, link(&it.action));
            let mut notes = Vec::new();
            if !it.flags.is_empty() {
                notes.push(it.flags.join(" "));
            }
            for a in &it.adverts {
                let min = if a.min == 0 {
                    String::new()
                } else {
                    format!(" min {}", a.min)
                };
                notes.push(format!("{} {:+}{min} ({})", a.motive, a.delta, a.groups.join(" ")));
            }
            if !notes.is_empty() {
                let _ = writeln!(out, "     {}", notes.join("; "));
            }
        }
    }
    if !o.events.is_empty() {
        out.push_str("Events:\n");
        for e in &o.events {
            let action = e.action.as_ref().map(link).unwrap_or_else(|| "none".to_owned());
            let guard = e
                .guard
                .as_ref()
                .map(|g| format!(", guard {}", link(g)))
                .unwrap_or_default();
            let _ = writeln!(out, "  {}: {action}{guard}", e.event);
        }
    }
    if !o.trees.is_empty() {
        let _ = writeln!(out, "Trees ({}):", o.trees.len());
        for t in &o.trees {
            let _ = writeln!(out, "  {}", named(t));
        }
    }
    tables(&mut out, "Constants", &o.constants, "value", "values");
    tables(&mut out, "Strings", &o.strings, "string", "strings");
    let _ = writeln!(out, "{} resources in the group", o.files.len());
    out
}

pub fn library_entity(l: &api::LibraryEntity) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}  {}",
        l.library.name.as_deref().unwrap_or("Unnamed library"),
        l.uri
    );
    let _ = writeln!(out, "Used by {}:", l.users.len());
    for u in &l.users {
        let _ = writeln!(out, "  {}", named(u));
    }
    let _ = writeln!(out, "Trees ({}):", l.trees.len());
    for t in &l.trees {
        let _ = writeln!(out, "  {}", named(t));
    }
    tables(&mut out, "Constants", &l.constants, "value", "values");
    tables(&mut out, "Strings", &l.strings, "string", "strings");
    out
}

pub fn tree(t: &api::Tree) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}  {}",
        named(&api::Named {
            key: t.key.clone(),
            name: t.name.clone()
        }),
        t.uri
    );
    let copies = match t.copies {
        0 | 1 => String::new(),
        n => format!(", {n} live copies: plumb resource overrides"),
    };
    let _ = writeln!(
        out,
        "{} tree in {}{copies}",
        t.scope,
        place(t.layer, &t.pack, &t.package)
    );
    let names = |n: &[String]| {
        if n.is_empty() {
            String::new()
        } else {
            format!(" ({})", n.join(", "))
        }
    };
    let _ = writeln!(
        out,
        "{}, {}{}, {}{}",
        count(t.nodes, "node", "nodes"),
        count(t.args, "param", "params"),
        names(&t.param_names),
        count(t.locals, "local", "locals"),
        names(&t.local_names)
    );
    if !t.objects.is_empty() {
        let _ = writeln!(
            out,
            "Objects: {}",
            t.objects.iter().map(named).collect::<Vec<_>>().join(", ")
        );
    }
    if let Some(l) = &t.library {
        let _ = writeln!(out, "Library: {}", library(l));
    }
    let _ = writeln!(out, "Run by ({}):", t.runs.len());
    for r in &t.runs {
        let what = match (r.via.as_str(), &r.label) {
            ("hook" | "hook guard", Some(event)) => format!("{event} {}", r.via),
            (via, Some(menu)) => format!("{} \"{menu}\" {via}", site(via, r.site)),
            (via, None) => format!("{} {via}", site(via, r.site)),
        };
        let _ = writeln!(out, "  {} {what}", r.key);
    }
    let _ = writeln!(out, "Called by ({}):", t.callers.len());
    for c in &t.callers {
        let _ = writeln!(out, "  {}", named(c));
    }
    if t.more > 0 {
        let _ = writeln!(out, "  … and {} more: plumb resource callers", t.more);
    }
    let _ = writeln!(out, "Calls ({}):", t.callees.len());
    for c in &t.callees {
        let target = match &c.tree {
            Some(tree) => named(tree),
            None if c.depends_on_object => "the running object's".to_owned(),
            None => "not loaded".to_owned(),
        };
        let _ = writeln!(out, "  {} 0x{:04X} → {target}", c.scope, c.instance);
    }
    out
}

pub fn summary(s: &api::Summary) -> String {
    let name = s.name.as_ref().map(|n| format!(" \"{n}\"")).unwrap_or_default();
    let copies = match s.copies {
        0 | 1 => String::new(),
        n => format!(", {n} live copies"),
    };
    let note = match (s.type_name.as_str(), s.layer) {
        ("OLUA" | "GLUA", api::Layer::User) => format!("{}\n", crate::lua::NO_EFFECT_NOTE),
        _ => String::new(),
    };
    format!(
        "{}{name}\n{} in {}{copies}\n{note}Refers to {}, referred to by {}: plumb resource references\n",
        s.key,
        s.type_name,
        place(s.layer, &s.pack, &s.package),
        s.refers_to,
        s.referred_to_by
    )
}

pub fn call_tree(t: &api::CallTree) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} of {}",
        if t.direction == "callers" { "Callers" } else { "Callees" },
        named(&api::Named {
            key: t.key.clone(),
            name: t.name.clone()
        })
    );
    if t.nodes.is_empty() {
        out.push_str("  none\n");
    }
    for n in &t.nodes {
        let indent = "  ".repeat(n.depth as usize);
        let what = match (&n.key, &n.name) {
            (Some(key), Some(name)) => format!("{key} \"{name}\""),
            (Some(key), None) => key.clone(),
            (None, _) => String::new(),
        };
        let (label, via) = match (n.via.as_str(), &n.key, &n.label) {
            ("call", None, Some(why)) => (why.clone(), String::new()),
            ("call", _, _) => (String::new(), String::new()),
            ("hook" | "hook guard", _, Some(event)) => (String::new(), format!(" {event} {}", n.via)),
            (via, _, Some(menu)) => (format!(" \"{menu}\""), format!(" {via}")),
            (via, _, None) => (String::new(), format!(" {via}")),
        };
        let repeat = if n.repeat { " (above)" } else { "" };
        let more = match n.more {
            0 => String::new(),
            m => format!(" … {m} more"),
        };
        let _ = writeln!(out, "{indent}{what}{label}{via}{repeat}{more}");
    }
    if t.more > 0 {
        let _ = writeln!(out, "  … and {} more", t.more);
    }
    if t.truncated {
        out.push_str("(cut short at the node limit)\n");
    }
    out
}

/// The category tree with object counts and the paths `objects` takes; empty categories left
/// out.
pub fn catalog(roots: &[api::Category]) -> String {
    fn walk(out: &mut Vec<(usize, String, u32, String)>, cats: &[api::Category], depth: usize) {
        for c in cats.iter().filter(|c| c.count > 0) {
            out.push((depth, c.path.clone(), c.count, c.name.clone()));
            walk(out, &c.children, depth + 1);
        }
    }
    let mut rows = Vec::new();
    walk(&mut rows, roots, 0);
    let width = rows.iter().map(|(d, p, ..)| d * 2 + p.len()).max().unwrap_or(0);
    let mut out = String::new();
    for (depth, path, count, name) in rows {
        let at = format!("{}{path}", "  ".repeat(depth));
        let _ = writeln!(out, "{at:<width$}  {count:>5}  {name}");
    }
    out
}

/// A page of a category's objects by key, with each one's category below `under` when it is
/// deeper.
pub fn objects(under: &str, page: &api::Page<api::ObjectSummary>) -> String {
    let under = under.trim_matches('/');
    let mut out = String::new();
    let shown = page.items.len() as u32;
    let range = match shown {
        0 => String::new(),
        _ if shown == page.total => String::new(),
        _ => format!(", {}–{}", page.offset + 1, page.offset + shown),
    };
    let _ = writeln!(
        out,
        "{}: {}{range}",
        if under.is_empty() { "All objects" } else { under },
        count(page.total, "object", "objects")
    );
    let price = page
        .items
        .iter()
        .map(|o| o.price.to_string().len() + 1)
        .max()
        .unwrap_or(0);
    for o in &page.items {
        let mut notes = Vec::new();
        let rest = if under.is_empty() {
            Some(o.category.as_str())
        } else {
            o.category.strip_prefix(under).and_then(|r| r.strip_prefix('/'))
        };
        notes.extend(rest.map(str::to_owned));
        notes.extend(o.pack.clone());
        if o.layer == api::Layer::User {
            notes.push("user content".to_owned());
        }
        notes.extend(o.library.clone());
        let ratings: Vec<String> = o.ratings.iter().map(|r| format!("{} {:+}", r.need, r.value)).collect();
        if !ratings.is_empty() {
            notes.push(ratings.join(" "));
        }
        let _ = writeln!(
            out,
            "{}  {:>price$}  \"{}\"  ({})",
            o.key,
            format!("§{}", o.price),
            o.name,
            notes.join(", ")
        );
    }
    out
}

/// The mods in the game folder, a line per package; premade neighbourhoods as a count per pack.
pub fn game_mods(mods: &api::GameMods) -> String {
    if mods.groups.is_empty() {
        return "No mods in the game folder.\n".to_owned();
    }
    let mut out = String::new();
    for g in &mods.groups {
        let n = g.packages.len() as u32;
        let title = match g.kind {
            api::GameModKind::Known => g.name.clone().unwrap_or_default(),
            api::GameModKind::Replaced => "Replaced Maxis files".to_owned(),
            api::GameModKind::Added => "Added packages".to_owned(),
            api::GameModKind::Unknown => "Probably not Maxis's".to_owned(),
            api::GameModKind::Neighbourhoods => "Premade neighbourhoods with other dates".to_owned(),
        };
        let _ = writeln!(out, "{title}: {}", count(n, "package", "packages"));
        if g.kind == api::GameModKind::Neighbourhoods {
            let mut packs: Vec<(&str, u32)> = Vec::new();
            for p in &g.packages {
                match packs.iter_mut().find(|(pack, _)| *pack == p.pack) {
                    Some((_, n)) => *n += 1,
                    None => packs.push((&p.pack, 1)),
                }
            }
            let packs: Vec<String> = packs.iter().map(|(pack, n)| format!("{pack} {n}")).collect();
            let _ = writeln!(out, "  {}", packs.join(", "));
            continue;
        }
        for p in &g.packages {
            let provenance = match p.provenance {
                Some(api::Provenance::MaxisReplaced) => "replaced",
                Some(api::Provenance::Added) => "added",
                Some(api::Provenance::Unknown) => "unknown",
                Some(api::Provenance::Maxis) | None => "maxis",
            };
            let confidence = match p.confidence {
                Some(api::Confidence::High) => "high",
                Some(api::Confidence::Medium) => "medium",
                Some(api::Confidence::Low) | None => "low",
            };
            let _ = writeln!(
                out,
                "  {} {}  {provenance}, {confidence}: {}",
                p.pack,
                p.rel,
                p.evidence.join(" ")
            );
        }
    }
    out
}
