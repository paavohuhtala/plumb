//! The text forms of the save answers, printed by `plumb resource hoods` and its siblings and
//! returned by the MCP tools of the same names.

use std::fmt::Write as _;

use plumb_api as api;

fn or_unnamed(name: &Option<String>) -> &str {
    name.as_deref().unwrap_or("(unnamed)")
}

fn sim_line(s: &api::SimRef) -> String {
    format!("{} {}", s.uri, or_unnamed(&s.name))
}

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn join(parts: Vec<String>) -> String {
    parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn hoods(hoods: &[api::HoodSummary]) -> String {
    let mut out = String::new();
    if hoods.is_empty() {
        out.push_str("no neighbourhoods\n");
    }
    for h in hoods {
        let _ = writeln!(out, "{} {}", h.uri, or_unnamed(&h.name));
        for s in &h.subhoods {
            let kind = s.kind.as_deref().map(|k| format!(" ({k})")).unwrap_or_default();
            let _ = writeln!(out, "  {} {}{kind}", s.uri, or_unnamed(&s.name));
        }
    }
    out
}

pub fn hood(h: &api::HoodView) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{} {}", h.uri, or_unnamed(&h.name));
    let mut about = vec![h.kind.clone().unwrap_or_default()];
    about.push(match (&h.origin, &h.pack) {
        (api::HoodOrigin::Template, Some(pack)) => format!("{pack} template"),
        (api::HoodOrigin::Template, None) => "template".to_owned(),
        (api::HoodOrigin::Copy, _) => "working copy".to_owned(),
        (api::HoodOrigin::User, _) => String::new(),
    });
    about.extend(h.uid.map(|u| format!("UID {u:#X}")));
    let _ = writeln!(out, "{}", join(about));
    if let Some(d) = h.description.as_deref().filter(|d| !d.is_empty()) {
        let _ = writeln!(out, "{}", d.trim());
    }
    if let Some(parent) = &h.parent {
        let _ = writeln!(out, "in {parent}");
    }
    let c = &h.counts;
    let _ = writeln!(
        out,
        "\n{}, {}, {}, {}, {}; {} with {} unread; next NID {}",
        plural(c.sims, "sim", "sims"),
        plural(c.families, "family", "families"),
        plural(c.lots, "lot", "lots"),
        plural(c.relationships, "relationship", "relationships"),
        plural(c.memories, "memory", "memories"),
        plural(c.sdna, "SDNA", "SDNAs"),
        c.orphan_sdna,
        c.next_nid.map_or("unknown".to_owned(), |n| format!("{n:#06X}")),
    );
    if !h.subhoods.is_empty() {
        out.push_str("\nSub-neighbourhoods:\n");
        for s in &h.subhoods {
            let kind = s.kind.as_deref().map(|k| format!(" ({k})")).unwrap_or_default();
            let _ = writeln!(out, "  {} {}{kind}", s.uri, or_unnamed(&s.name));
        }
    }
    if !h.families.is_empty() {
        out.push_str("\nFamilies:\n");
        for f in &h.families {
            let home = f
                .lot
                .as_ref()
                .map(|l| format!(", on {} {}", l.uri, or_unnamed(&l.name)));
            let _ = writeln!(
                out,
                "  {} {}: §{}, {}{}",
                f.uri,
                or_unnamed(&f.name),
                f.funds,
                plural(f.members.len() as u32, "member", "members"),
                home.unwrap_or_default()
            );
        }
    }
    if !h.lots.is_empty() {
        out.push_str("\nLots:\n");
        out.push_str(&lot_rows(&h.lots, "  "));
    }
    if !h.problems.is_empty() {
        out.push('\n');
        out.push_str(&problems(&h.problems));
    }
    out
}

fn lot_rows(lots: &[api::LotRow], indent: &str) -> String {
    let mut out = String::new();
    for l in lots {
        let mut notes = vec![l.kind.clone().unwrap_or_default(), format!("{}×{}", l.width, l.depth)];
        notes.extend(l.family.as_ref().map(|f| format!("{} {}", f.uri, or_unnamed(&f.name))));
        notes.extend(l.owner.as_ref().map(|o| format!("owner {}", sim_line(o))));
        if !l.has_package {
            notes.push("no lot package".to_owned());
        }
        let _ = writeln!(out, "{indent}{} {}: {}", l.uri, or_unnamed(&l.name), join(notes));
    }
    out
}

pub fn lots(lots: &[api::LotRow]) -> String {
    if lots.is_empty() {
        return "no lots\n".to_owned();
    }
    lot_rows(lots, "")
}

pub fn sims(page: &api::Page<api::SimRow>) -> String {
    let mut out = String::new();
    let shown = page.items.len() as u32;
    let range = if shown == page.total || shown == 0 {
        String::new()
    } else {
        format!(", {}–{}", page.offset + 1, page.offset + shown)
    };
    let _ = writeln!(out, "{}{range}", plural(page.total, "sim", "sims"));
    for s in &page.items {
        let mut notes = vec![s.age.clone().unwrap_or_default(), s.gender.clone().unwrap_or_default()];
        if s.species.as_deref().is_some_and(|sp| sp != "human") {
            notes.extend(s.species.clone());
        }
        notes.extend(s.family.as_ref().map(|f| or_unnamed(&f.name).to_owned()));
        notes.extend(s.career.as_ref().map(guid));
        if !s.has_character {
            notes.push("no character file".to_owned());
        }
        let _ = writeln!(out, "{} {}: {}", s.uri, or_unnamed(&s.name), join(notes));
    }
    out
}

fn guid(g: &api::GuidRef) -> String {
    match &g.name {
        Some(name) => name.clone(),
        None => format!("{:#010X}", g.guid),
    }
}

pub fn sim(s: &api::SimSheet) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{} {}", s.uri, or_unnamed(&s.name));
    let mut about = vec![
        s.age.clone().unwrap_or_default(),
        s.gender.clone().unwrap_or_default(),
        s.species.clone().unwrap_or_default(),
    ];
    about.extend(s.family.as_ref().map(|f| format!("{} {}", f.uri, or_unnamed(&f.name))));
    let _ = writeln!(out, "{}", join(about));
    if let Some(d) = s.description.as_deref().filter(|d| !d.trim().is_empty()) {
        let _ = writeln!(out, "{}", d.trim());
    }
    let character = s.character.as_deref().unwrap_or("no character file");
    let _ = writeln!(
        out,
        "sim ID {:#010X}, {character}, SDSC format {:#X}, person data {:#X}",
        s.sim_id, s.format, s.data_version
    );
    let _ = writeln!(
        out,
        "\nAspiration {} ({} points), {} days left in this age",
        s.aspiration.as_deref().unwrap_or("unknown"),
        s.aspiration_score,
        s.age_days_left
    );
    if let Some(c) = &s.career {
        let _ = writeln!(
            out,
            "Career {}, level {}, performance {}",
            guid(c),
            s.career_level,
            s.career_performance
        );
    }
    if let Some(school) = &s.school {
        let _ = writeln!(out, "School {}, grade {}", guid(school), s.school_grade);
    }
    if let Some(m) = &s.major {
        let _ = writeln!(out, "Major {}", guid(m));
    }
    out.push_str("\nPersonality (genetic):");
    for t in &s.personality {
        let _ = write!(out, " {} {} ({})", t.name, t.value / 100, t.genetic / 100);
    }
    out.push_str("\nSkills:");
    for v in &s.skills {
        let _ = write!(out, " {} {}", v.name, v.value / 100);
    }
    out.push_str("\nInterests:");
    for v in &s.interests {
        let _ = write!(out, " {} {}", v.name, v.value / 100);
    }
    out.push_str("\nMotive decay per day:");
    for v in &s.decay {
        let _ = write!(out, " {} {}", v.name, v.value);
    }
    let _ = writeln!(
        out,
        "\n\n{}, {}",
        plural(s.relationships, "relationship", "relationships"),
        plural(s.memories, "memory", "memories")
    );
    if !s.copies.is_empty() {
        out.push_str("Also in:");
        for c in &s.copies {
            let _ = write!(out, " {}", c.uri);
        }
        out.push('\n');
    }
    for b in &s.blocks {
        let set: Vec<String> = b
            .values
            .iter()
            .filter(|p| p.value != 0)
            .map(|p| {
                let name = p.name.clone().unwrap_or_else(|| format!("{:#04X}", p.index));
                format!("{name} {}", p.value)
            })
            .collect();
        let set = if set.is_empty() {
            "all zero".to_owned()
        } else {
            set.join(", ")
        };
        let _ = writeln!(out, "{}: {set}", b.pack);
    }
    if let Some(end) = s.end_byte {
        let _ = write!(out, "End byte {end}");
        if !s.collectibles.is_empty() {
            let bits: Vec<String> = s.collectibles.iter().map(u32::to_string).collect();
            let _ = write!(out, ", collectibles {}", bits.join(" "));
        }
        out.push('\n');
    }
    out.push_str("\nPerson data (nonzero):\n");
    for p in s.person_data.iter().filter(|p| p.value != 0) {
        let name = p
            .name
            .clone()
            .unwrap_or_else(|| format!("person_data_{:#04X}", p.index));
        let _ = writeln!(out, "  {:#04X} {name} = {}", p.index, p.value);
    }
    out
}

pub fn relationships(r: &api::Relationships) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}: {}",
        sim_line(&r.sim),
        plural(r.items.len() as u32, "relationship", "relationships")
    );
    let values = |v: &Option<api::RelationshipValues>| match v {
        None => "none".to_owned(),
        Some(v) => {
            let mut s = format!("{}/{}", v.daily, v.lifetime);
            let mut notes = v
                .flags
                .iter()
                .filter(|f| !matches!(f.as_str(), "known" | "flag 14"))
                .cloned()
                .collect::<Vec<_>>();
            notes.extend(v.family_relation.clone());
            if !notes.is_empty() {
                let _ = write!(s, " {}", notes.join(", "));
            }
            s
        }
    };
    for row in &r.items {
        let unlisted = if row.listed { "" } else { "  (not in the relation list)" };
        let _ = writeln!(
            out,
            "  {}: out {}, in {}{unlisted}",
            sim_line(&row.other),
            values(&row.outgoing),
            values(&row.incoming)
        );
    }
    if !r.ties.is_empty() {
        out.push_str("\nFamily ties:\n");
        for t in &r.ties {
            let _ = writeln!(out, "  {} {}", t.kind, sim_line(&t.other));
        }
    }
    out
}

fn memory_row(out: &mut String, m: &api::MemoryRow) {
    let mut notes = Vec::new();
    if m.kind == api::MemoryKind::Gossip
        && let Some(owner) = &m.owner
    {
        notes.push(format!("of {}", or_unnamed(&owner.name)));
    }
    notes.extend(m.subject.as_ref().map(|s| format!("about {}", or_unnamed(&s.name))));
    if m.inventory_number != 0 {
        notes.push(format!("inventory {}", m.inventory_number));
    }
    if m.internal {
        notes.push("internal".to_owned());
    }
    if !m.visible && m.kind != api::MemoryKind::Token {
        notes.push("hidden".to_owned());
    }
    let place = m.uri.clone().unwrap_or_else(|| "  ".to_owned());
    let notes = join(notes);
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({notes})")
    };
    let _ = writeln!(out, "  {place} {} {}{notes}", m.kind, guid(&m.object));
}

pub fn memories(m: &api::Memories) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}: {}, {}",
        sim_line(&m.sim),
        plural(m.memories.len() as u32, "memory", "memories"),
        plural(m.tokens.len() as u32, "token or item", "tokens and items")
    );
    for row in &m.memories {
        memory_row(&mut out, row);
    }
    if !m.tokens.is_empty() {
        out.push_str("\nTokens and inventory:\n");
        for row in &m.tokens {
            memory_row(&mut out, row);
        }
    }
    out
}

pub fn lot(l: &api::LotView) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{} {}", l.uri, or_unnamed(&l.name));
    let mut about = vec![l.kind.clone().unwrap_or_default(), format!("{}×{}", l.width, l.depth)];
    if !l.roads.is_empty() {
        about.push(format!("roads {}", l.roads.join(" ")));
    }
    about.push(format!("at {}, {}", l.x, l.y));
    let _ = writeln!(out, "{}", join(about));
    if let Some(d) = l.description.as_deref().filter(|d| !d.trim().is_empty()) {
        let _ = writeln!(out, "{}", d.trim());
    }
    if let Some(f) = &l.family {
        let _ = writeln!(out, "\nFamily {} {}", f.uri, or_unnamed(&f.name));
        for r in &l.residents {
            let _ = writeln!(out, "  {}", sim_line(r));
        }
    }
    if let Some(o) = &l.owner {
        let _ = writeln!(out, "Owner {}", sim_line(o));
    }
    if !l.sublots.is_empty() {
        let list: Vec<String> = l.sublots.iter().map(u32::to_string).collect();
        let _ = writeln!(out, "Sub-lots {}", list.join(", "));
    }
    let _ = writeln!(
        out,
        "{}, LTXT version {:#X}",
        l.package.as_deref().unwrap_or("no lot package"),
        l.version
    );
    out
}

fn problems(problems: &[api::SaveProblem]) -> String {
    let mut out = String::new();
    for p in problems {
        let _ = writeln!(out, "{} {}: {}", p.severity, p.uri, p.message);
    }
    out
}

pub fn check(c: &api::SaveCheck) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", c.uri);
    for t in &c.types {
        let mut notes = Vec::new();
        if t.differs > 0 {
            notes.push(format!("{} differ", t.differs));
        }
        if t.failed > 0 {
            notes.push(format!("{} failed", t.failed));
        }
        let notes = if notes.is_empty() {
            String::new()
        } else {
            format!(", {}", notes.join(", "))
        };
        let _ = writeln!(
            out,
            "  {} {} of {} round-trip{notes}",
            t.type_name, t.round_trip, t.resources
        );
    }
    let count = |s: api::Severity| c.problems.iter().filter(|p| p.severity == s).count() as u32;
    let _ = writeln!(
        out,
        "\n{}, {}, {}",
        plural(count(api::Severity::Error), "error", "errors"),
        plural(count(api::Severity::Warning), "warning", "warnings"),
        plural(count(api::Severity::Info), "note", "notes")
    );
    out.push_str(&problems(&c.problems));
    out
}

fn copy_line(c: &api::CopySummary) -> String {
    let state = if c.fresh {
        "up to date".to_owned()
    } else if c.changed_since.is_empty() {
        "can't tell if it is up to date".to_owned()
    } else {
        format!(
            "stale, {} changed since",
            plural(c.changed_since.len() as u32, "file", "files")
        )
    };
    format!(
        "{}: {}, from {}, taken {}, {state}",
        c.hood,
        plural(c.edits, "edit", "edits"),
        c.source,
        c.taken
    )
}

pub fn copies(copies: &[api::CopySummary]) -> String {
    if copies.is_empty() {
        return "no working copies\n".to_owned();
    }
    copies.iter().map(|c| format!("{}\n", copy_line(c))).collect()
}

/// A new or discarded copy, in one line.
pub fn copy(c: &api::CopySummary) -> String {
    format!("{}\n", copy_line(c))
}

fn field_diffs(edits: &[api::FieldDiff]) -> String {
    let mut out = String::new();
    for e in edits {
        let label = e.label.as_deref().map(|l| format!(" {l}")).unwrap_or_default();
        let unverified = if e.verified { "" } else { " (not checked in game)" };
        let _ = writeln!(
            out,
            "  {}{label} {}: {} -> {}{unverified}",
            e.target, e.field, e.old, e.new
        );
    }
    out
}

pub fn diff(d: &api::SaveDiff) -> String {
    let mut out = format!("{}\n", copy_line(&d.copy));
    if d.edits.is_empty() {
        out.push_str("no edits\n");
    } else {
        out.push_str(&field_diffs(&d.edits));
        let _ = writeln!(out, "changes {}", d.copy.changed_files.join(", "));
    }
    out
}

pub fn edited(e: &api::SaveEdited) -> String {
    let mut out = format!("{}\n", copy_line(&e.copy));
    out.push_str(&field_diffs(&e.edits));
    out.push_str(&problems(&e.warnings));
    out
}

pub fn rebased(r: &api::SaveRebase) -> String {
    let mut out = format!("{}\n", copy_line(&r.copy));
    let _ = writeln!(
        out,
        "{} applied again",
        plural(r.replayed.len() as u32, "edit", "edits")
    );
    if !r.conflicts.is_empty() {
        let _ = writeln!(out, "{} dropped:", plural(r.conflicts.len() as u32, "edit", "edits"));
        for c in &r.conflicts {
            let label = c.label.as_deref().map(|l| format!(" {l}")).unwrap_or_default();
            let _ = writeln!(
                out,
                "  {}{label} {} {} -> {}: {}",
                c.target, c.field, c.old, c.new, c.reason
            );
        }
    }
    out
}
