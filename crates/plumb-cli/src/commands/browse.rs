//! `plumb browse` (hidden until the web UI's object view replaces it): an HTML page per object with its interactions, its entry points and every BHAV
//! they reach, disassembled as `.sasm` with calls and jumps linked.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use plumb_core::dbpf::Entry;
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::bin::filename_text;
use plumb_resources::objd::field;
use plumb_resources::trcn::TrcnBody;
use plumb_resources::ttab::TtabBody;
use plumb_resources::{Bcon, Bhav, Glob, Objd, Objf, StrTable, Trcn, Ttab};
use simantics_asm::{Context as NameContext, Frame, Symbols, disassemble, mnemonic, names::ENTRY_POINTS};

use clap::Args;

use crate::config::Config;
use crate::context;
use plumb_source::PackageSymbols;

/// Group of the global BHAVs in `objects.package`.
use plumb_core::GLOBAL_GROUP;
const ENGLISH: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Scope {
    Private,
    Semiglobal,
    Global,
}

impl Scope {
    fn of(opcode: u16) -> Option<Self> {
        match opcode {
            0x0100..=0x0FFF => Some(Self::Global),
            0x1000..=0x1FFF => Some(Self::Private),
            0x2000..=0x2710 => Some(Self::Semiglobal),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Semiglobal => "semiglobal",
            Self::Global => "global",
        }
    }
}

/// A tree as seen from one object: in that context every call resolves, because private calls
/// reach the object's group and semi-global calls its semi-global.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Tree {
    scope: Scope,
    instance: u16,
}

impl Tree {
    fn of(opcode: u16) -> Option<Self> {
        Scope::of(opcode).map(|scope| Self {
            scope,
            instance: opcode,
        })
    }

    fn id(self) -> String {
        format!("{}{:04X}", &self.scope.name()[..1], self.instance)
    }
}

struct Index<'a> {
    package: &'a Package,
    entries: HashMap<ResourceKey, &'a Entry>,
    symbols: PackageSymbols<'a>,
}

impl Index<'_> {
    fn find(&self, type_id: TypeId, group: u32, instance: u32) -> Option<&Entry> {
        self.entries
            .get(&ResourceKey::new(type_id, group, instance, 0))
            .copied()
    }

    fn in_group(&self, type_id: TypeId, group: u32) -> impl Iterator<Item = &Entry> {
        let mut found: Vec<_> = self
            .package
            .entries_of_type(type_id)
            .filter(|e| e.key.group == group)
            .collect();
        found.sort_by_key(|e| e.key);
        found.into_iter()
    }

    fn strings(&self, type_id: TypeId, group: u32, instance: u32) -> Option<StrTable> {
        let entry = self.find(type_id, group, instance)?;
        StrTable::parse(&self.package.read(entry).ok()?).ok()
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

struct ObjectInfo {
    group: u32,
    instance: u32,
    objd: Objd,
    catalog_name: Option<String>,
}

impl ObjectInfo {
    fn title(&self) -> String {
        match &self.catalog_name {
            Some(c) if !c.is_empty() && *c != filename_text(&self.objd.filename) => {
                format!("{} ({c})", filename_text(&self.objd.filename))
            }
            _ => filename_text(&self.objd.filename),
        }
    }
}

/// Write an HTML page per matching object: its interactions, entry points and every BHAV they
/// reach, disassembled with calls linked.
#[derive(Args)]
pub struct Browse {
    /// Text to find in object names (catalog name or OBJD filename).
    query: String,
    /// Package to read (default: the newest pack's objects.package).
    #[arg(long)]
    package: Option<PathBuf>,
    /// Only interactions whose menu text contains this, and the trees they reach.
    #[arg(long)]
    interaction: Option<String>,
    /// Output folder (default: docs/local/browse next to the config file).
    #[arg(short, long)]
    out: Option<PathBuf>,
}

impl Browse {
    pub fn run(self, cx: &context::Context) -> Result<()> {
        let config = match &self.package {
            Some(_) => cx.config().ok(),
            None => Some(cx.config()?),
        };
        let out = match (self.out, config) {
            (Some(out), _) => out,
            (None, Some(config)) => config.local_dir("browse"),
            (None, None) => PathBuf::from("docs/local/browse"),
        };
        cx.check_output(&out)?;
        run(
            config,
            &self.query,
            self.package.as_deref(),
            self.interaction.as_deref(),
            &out,
        )
    }
}

fn run(
    config: Option<&Config>,
    query: &str,
    package: Option<&Path>,
    interaction: Option<&str>,
    out: &Path,
) -> Result<()> {
    let path = match package {
        Some(p) => p.to_path_buf(),
        None => config
            .context("--package or a config file is needed")?
            .objects_package()?,
    };
    let package = Package::open(&path).with_context(|| format!("opening {}", path.display()))?;
    let index = Index {
        package: &package,
        entries: package.entries.iter().map(|e| (e.key, e)).collect(),
        symbols: PackageSymbols::new(&package),
    };

    let mut objects = Vec::new();
    for entry in package.entries_of_type(TypeId::OBJD) {
        let Ok(objd) = Objd::parse(&package.read(entry)?) else {
            continue;
        };
        let catalog_name = index
            .strings(
                TypeId::CTSS,
                entry.key.group,
                objd.fields[field::CATALOG_STRINGS_ID] as u32,
            )
            .and_then(|t| t.get_or_default(ENGLISH, 0).map(|e| text(&e.value)));
        objects.push(ObjectInfo {
            group: entry.key.group,
            instance: entry.key.instance,
            objd,
            catalog_name,
        });
    }
    let needle = query.to_lowercase();
    let mut groups: BTreeMap<u32, Vec<&ObjectInfo>> = BTreeMap::new();
    for o in &objects {
        groups.entry(o.group).or_default().push(o);
    }
    let matches: Vec<_> = groups
        .iter()
        .filter(|(_, objs)| objs.iter().any(|o| o.title().to_lowercase().contains(&needle)))
        .collect();
    if matches.is_empty() {
        bail!("no object matches {query:?}");
    }

    std::fs::create_dir_all(out)?;
    let mut pages = Vec::new();
    for &(&group, objs) in &matches {
        let page = Page::build(&index, group, objs, interaction)?;
        if page.trees.is_empty() {
            continue;
        }
        let file = format!("{}.html", slug(&objs[0].title(), group));
        std::fs::write(out.join(&file), page.render())?;
        println!("{file}: {} ({} trees)", page.title, page.trees.len());
        pages.push((file, page.title, page.trees.len()));
    }
    if pages.len() > 1 {
        let mut body = String::new();
        writeln!(body, "<h1>Objects matching “{}”</h1><ul class=\"index\">", esc(query)).unwrap();
        for (file, title, count) in &pages {
            writeln!(
                body,
                "<li><a href=\"{file}\">{}</a> <span class=\"dim\">{count} trees</span></li>",
                esc(title)
            )
            .unwrap();
        }
        body.push_str("</ul>");
        std::fs::write(out.join("index.html"), document(query, "", &body))?;
        println!("index.html: {} objects", pages.len());
    }
    Ok(())
}

fn slug(title: &str, group: u32) -> String {
    let mut s: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    format!("{}-{group:08x}", s.trim_matches('-'))
}

struct Interaction {
    menu: String,
    action: Option<Tree>,
    guard: Option<Tree>,
    autonomy: u32,
    flags: u16,
}

struct Page {
    title: String,
    group: u32,
    semiglobal: Option<(String, u32)>,
    objects: Vec<String>,
    interactions: Vec<Interaction>,
    functions: Vec<(usize, Option<Tree>, Option<Tree>)>,
    trees: BTreeMap<Tree, Bhav>,
    callers: HashMap<Tree, BTreeSet<Tree>>,
    names: HashMap<Tree, String>,
    constants: HashMap<(&'static str, u16), Constants>,
    /// The object's names: in its context every scope resolves.
    symbols: Symbols,
    frames: HashMap<Tree, Frame>,
}

/// A BCON with its TRCN labels.
struct Constants {
    name: String,
    values: Vec<i16>,
    labels: Vec<String>,
}

impl Page {
    fn build(index: &Index, group: u32, objs: &[&ObjectInfo], filter: Option<&str>) -> Result<Self> {
        let package = index.package;
        let semiglobal = index
            .in_group(TypeId::GLOB, group)
            .find_map(|e| Glob::parse(&package.read(e).ok()?).ok())
            .and_then(|g| Some((text(g.semiglobal_name()?), g.semiglobal_group()?)));
        let group_of = |scope: Scope| match scope {
            Scope::Private => Some(group),
            Scope::Semiglobal => semiglobal.as_ref().map(|s| s.1),
            Scope::Global => Some(GLOBAL_GROUP),
        };
        let load = |tree: Tree| -> Option<Bhav> {
            let entry = index.find(TypeId::BHAV, group_of(tree.scope)?, tree.instance as u32)?;
            Bhav::parse(&package.read(entry).ok()?).ok()
        };

        let filter = filter.map(str::to_lowercase);
        let mut roots = Vec::new();
        let mut interactions = Vec::new();
        let tables: BTreeSet<u32> = objs
            .iter()
            .map(|o| o.objd.fields[field::INTERACTION_TABLE_ID] as u32)
            .collect();
        for table in tables {
            // An object without its own table uses its semi-global's.
            let found = [Some(group), semiglobal.as_ref().map(|s| s.1)]
                .into_iter()
                .flatten()
                .find_map(|g| Some((g, index.find(TypeId::TTAB, g, table)?)));
            let Some((ttab_group, entry)) = found else { continue };
            let Ok(ttab) = Ttab::parse(&package.read(entry)?) else {
                continue;
            };
            let TtabBody::Table(t) = ttab.body else { continue };
            let menus = index.strings(TypeId::TTAS, ttab_group, table);
            for i in &t.interactions {
                let menu = menus
                    .as_ref()
                    .and_then(|m| m.get_or_default(ENGLISH, i.string_index as usize))
                    .map_or_else(|| format!("#{}", i.string_index), |e| text(&e.value));
                if filter.as_ref().is_some_and(|f| !menu.to_lowercase().contains(f)) {
                    continue;
                }
                let action = Tree::of(i.action);
                let guard = Tree::of(i.guard);
                roots.extend(action.into_iter().chain(guard));
                interactions.push(Interaction {
                    menu,
                    action,
                    guard,
                    autonomy: i.autonomy,
                    flags: i.flags,
                });
            }
        }
        let mut functions = Vec::new();
        if filter.is_none() {
            for entry in index.in_group(TypeId::OBJF, group) {
                let Ok(objf) = Objf::parse(&package.read(entry)?) else {
                    continue;
                };
                for (i, hook) in objf.hooks.iter().enumerate() {
                    let (guard, action) = (Tree::of(hook.guard), Tree::of(hook.action));
                    if guard.is_some() || action.is_some() {
                        roots.extend(action.into_iter().chain(guard));
                        functions.push((i, guard, action));
                    }
                }
            }
            for entry in index.in_group(TypeId::BHAV, group) {
                roots.extend(Tree::of(entry.key.instance as u16).filter(|t| t.scope == Scope::Private));
            }
        }

        let mut trees = BTreeMap::new();
        let mut callers: HashMap<Tree, BTreeSet<Tree>> = HashMap::new();
        let mut queue: VecDeque<_> = roots.into();
        while let Some(tree) = queue.pop_front() {
            if trees.contains_key(&tree) {
                continue;
            }
            let Some(bhav) = load(tree) else { continue };
            for node in &bhav.nodes {
                if let Some(callee) = Tree::of(node.opcode) {
                    callers.entry(callee).or_default().insert(tree);
                    queue.push_back(callee);
                }
            }
            trees.insert(tree, bhav);
        }
        let names = trees.iter().map(|(&t, b)| (t, b.name())).collect();
        let mut constants = HashMap::new();
        for scope in [Scope::Private, Scope::Semiglobal, Scope::Global] {
            let Some(g) = group_of(scope) else { continue };
            for entry in index.in_group(TypeId::BCON, g) {
                let Ok(bcon) = Bcon::parse(&package.read(entry)?) else {
                    continue;
                };
                let labels = index
                    .find(TypeId::TRCN, g, entry.key.instance)
                    .and_then(|e| Trcn::parse(&package.read(e).ok()?).ok())
                    .map(|t| match t.body {
                        TrcnBody::Labels(l) => l.items.iter().map(|i| text(&i.name)).collect(),
                        TrcnBody::Opaque(_) => Vec::new(),
                    })
                    .unwrap_or_default();
                let c = Constants {
                    name: filename_text(&bcon.filename),
                    values: bcon.values,
                    labels,
                };
                constants.insert((scope.name(), entry.key.instance as u16), c);
            }
        }
        let frames = trees
            .keys()
            .filter_map(|&t| Some((t, index.symbols.frame(group_of(t.scope)?, t.instance as u32))))
            .collect();
        let objects = objs
            .iter()
            .map(|o| {
                format!(
                    "{} — GUID 0x{:08X}, OBJD 0x{:04X}",
                    o.title(),
                    o.objd.guid(),
                    o.instance
                )
            })
            .collect();
        Ok(Self {
            title: objs[0].title(),
            group,
            semiglobal,
            objects,
            interactions,
            functions,
            trees,
            callers,
            names,
            constants,
            symbols: index.symbols.for_object(group),
            frames,
        })
    }

    fn link(&self, tree: Option<Tree>) -> String {
        let Some(tree) = tree else {
            return String::from("<span class=\"dim\">—</span>");
        };
        match self.names.get(&tree) {
            Some(name) => format!(
                "<a href=\"#{}\">{}</a> <span class=\"dim\">{} 0x{:04X}</span>",
                tree.id(),
                esc(name),
                tree.scope.name(),
                tree.instance
            ),
            None => format!(
                "<span class=\"missing\">{} 0x{:04X}</span>",
                tree.scope.name(),
                tree.instance
            ),
        }
    }

    fn render(&self) -> String {
        let mut b = String::new();
        writeln!(b, "<h1>{}</h1>", esc(&self.title)).unwrap();
        write!(b, "<p class=\"dim\">Group 0x{:08X}", self.group).unwrap();
        if let Some((name, g)) = &self.semiglobal {
            write!(b, " · semi-global {} (0x{g:08X})", esc(name)).unwrap();
        }
        b.push_str("</p>\n<ul class=\"objects\">");
        for o in &self.objects {
            write!(b, "<li>{}</li>", esc(o)).unwrap();
        }
        b.push_str("</ul>\n");

        if !self.interactions.is_empty() {
            b.push_str("<h2 id=\"interactions\">Interactions</h2>\n<table><tr><th>Menu</th><th>Action</th><th>Guard</th><th>Autonomy</th><th>Flags</th></tr>\n");
            for i in &self.interactions {
                writeln!(
                    b,
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>0x{:04X}</td></tr>",
                    esc(&i.menu),
                    self.link(i.action),
                    self.link(i.guard),
                    i.autonomy,
                    i.flags
                )
                .unwrap();
            }
            b.push_str("</table>\n");
        }
        if !self.functions.is_empty() {
            b.push_str("<h2 id=\"entry-points\">Entry points</h2>\n<table><tr><th>Entry point</th><th>Action</th><th>Guard</th></tr>\n");
            for &(i, guard, action) in &self.functions {
                let name = ENTRY_POINTS
                    .iter()
                    .find(|&&(k, _)| k as usize == i)
                    .map_or_else(|| format!("#{i}"), |(_, n)| n.to_string());
                writeln!(
                    b,
                    "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                    esc(&name),
                    self.link(action),
                    self.link(guard)
                )
                .unwrap();
            }
            b.push_str("</table>\n");
        }

        let mut nav = String::new();
        let mut scope = None;
        for (&tree, bhav) in &self.trees {
            if scope != Some(tree.scope) {
                if scope.is_some() {
                    nav.push_str("</ul>");
                }
                scope = Some(tree.scope);
                let count = self.trees.keys().filter(|t| t.scope == tree.scope).count();
                write!(
                    nav,
                    "<h3>{} <span class=\"dim\">{count}</span></h3><ul>",
                    tree.scope.name()
                )
                .unwrap();
                writeln!(b, "<h2>{} trees</h2>", capitalize(tree.scope.name())).unwrap();
            }
            write!(nav, "<li><a href=\"#{}\">{}</a></li>", tree.id(), esc(&bhav.name())).unwrap();
            self.render_tree(&mut b, tree, bhav);
        }
        nav.push_str("</ul>");
        document(&self.title, &nav, &b)
    }

    fn render_tree(&self, b: &mut String, tree: Tree, bhav: &Bhav) {
        let id = tree.id();
        writeln!(
            b,
            "<section id=\"{id}\"><h3>{} <span class=\"dim\">{} 0x{:04X} · {} args, {} locals</span></h3>",
            esc(&bhav.name()),
            tree.scope.name(),
            tree.instance,
            bhav.arg_count,
            bhav.local_count
        )
        .unwrap();
        if let Some(callers) = self.callers.get(&tree) {
            let links: Vec<_> = callers
                .iter()
                .filter(|&&c| c != tree)
                .map(|&c| format!("<a href=\"#{}\">{}</a>", c.id(), esc(&self.names[&c])))
                .collect();
            if !links.is_empty() {
                writeln!(b, "<p class=\"callers\">Called by {}</p>", links.join(", ")).unwrap();
            }
        }
        let frame = self.frames.get(&tree).cloned().unwrap_or_default();
        let cx = NameContext {
            symbols: &self.symbols,
            frame: &frame,
        };
        let sasm = disassemble(tree.instance as u32, bhav, cx);
        b.push_str("<pre>");
        // The header block and braces repeat what the heading says.
        let body = sasm.lines().skip_while(|l| !l.is_empty()).skip(1);
        for line in body.filter(|&l| l != "}") {
            self.render_line(b, &id, line);
            b.push('\n');
        }
        b.push_str("</pre></section>\n");
    }

    fn render_line(&self, b: &mut String, id: &str, line: &str) {
        let trimmed = line.trim_start();
        let indent = &line[..line.len() - trimmed.len()];
        if let Some(label) = trimmed.strip_suffix(':').filter(|l| is_label(l)) {
            write!(b, "<span class=\"label\" id=\"{id}-{label}\">{label}:</span>").unwrap();
            return;
        }
        b.push_str(indent);
        let (code, comment) = match trimmed.find(" // ") {
            Some(i) => (&trimmed[..i], Some(&trimmed[i + 1..])),
            None => (trimmed, None),
        };
        let (code, unused) = match code.find(" unused(") {
            Some(i) => (&code[..i], Some(&code[i..])),
            None => (code, None),
        };
        let start = b.len();
        let tokens = tokenize(code);
        let mut words = tokens.iter().enumerate().filter(|(_, t)| !t.trim().is_empty());
        let first_word = words.next().map(|(i, _)| i);
        let mut prev: Vec<&str> = Vec::new();
        // A named constant's value, written after the token at this index.
        let mut value_after: Option<(usize, String, i16)> = None;
        for (i, tok) in tokens.iter().enumerate() {
            let tok = *tok;
            let base = |t: &str| t.split('.').next().unwrap_or("").to_owned();
            let last = prev.last().copied().unwrap_or("");
            let before = prev.iter().rev().nth(1).map_or(String::new(), |t| base(t));
            if Some(i) == first_word
                && (mnemonic::opcode(&base(tok)).is_some() || matches!(base(tok).as_str(), "call" | "prim" | "expr"))
            {
                write!(b, "<span class=\"op\">{}</span>", esc(tok)).unwrap();
            } else if (last == "->" || last == "else") && is_label(tok) {
                write!(b, "<a class=\"target\" href=\"#{id}-{tok}\">{tok}</a>").unwrap();
            } else if (last == "->" || last == "else") && matches!(tok, "true" | "false" | "error") {
                write!(b, "<span class=\"exit\">{tok}</span>").unwrap();
            } else if tok.starts_with("0x") && (base(last) == "call" || before == "call") {
                let callee = u16::from_str_radix(&tok[2..], 16).ok().and_then(Tree::of);
                match callee.filter(|c| self.names.contains_key(c)) {
                    Some(c) => write!(
                        b,
                        "<a href=\"#{}\" title=\"{}\">{tok}</a>",
                        c.id(),
                        esc(&self.names[&c])
                    )
                    .unwrap(),
                    None => b.push_str(tok),
                }
            } else if tok.starts_with('"') && (base(last) == "call" || before == "call") {
                let callee = simantics_asm::Scope::ALL
                    .into_iter()
                    .find(|s| s.name() == last)
                    .and_then(|s| self.symbols.tree_by_name(s, tok.trim_matches('"')))
                    .and_then(Tree::of);
                match callee.filter(|c| self.names.contains_key(c)) {
                    Some(c) => write!(b, "<a href=\"#{}\">{}</a>", c.id(), esc(tok)).unwrap(),
                    None => b.push_str(&esc(tok)),
                }
            } else if let Some((at, tip, value)) = self.named_constant(&tokens, i) {
                b.push_str(&esc(tok));
                value_after = Some((at, tip, value));
            } else if tokens.get(i + 1) == Some(&":") && is_word(tok) {
                write!(b, "<span class=\"arg\">{tok}</span>").unwrap();
            } else {
                b.push_str(&esc(tok));
            }
            if let Some((at, tip, value)) = &value_after
                && *at == i
            {
                write!(b, "<span class=\"val\" title=\"{}\">={value}</span>", esc(tip)).unwrap();
                value_after = None;
            }
            if !tok.trim().is_empty() {
                prev.push(tok);
            }
        }
        let annotated = self.annotate_constants(&b[start..]);
        b.truncate(start);
        b.push_str(&annotated);
        if let Some(u) = unused {
            write!(b, "<span class=\"dim\">{}</span>", esc(u)).unwrap();
        }
        if let Some(c) = comment {
            write!(b, " <span class=\"comment\">{}</span>", esc(c)).unwrap();
        }
    }
}

impl Page {
    /// For a token naming a constant (`table.label`, or `table` followed by `[i]`): the token
    /// index to write the value after, the tooltip and the value.
    fn named_constant(&self, tokens: &[&str], i: usize) -> Option<(usize, String, i16)> {
        let mut parts: Vec<&str> = tokens[i].split('.').collect();
        let scope = simantics_asm::Scope::ALL
            .into_iter()
            .find(|s| Some(&s.name()) == parts.first());
        if scope.is_some() {
            parts.remove(0);
        }
        let (table, label) = (*parts.first()?, parts.get(1).copied());
        let (scope, instance, labels) = match scope {
            Some(s) => {
                let (i, l) = self.symbols.constant_in(s, table)?;
                (s, i, l)
            }
            None => self.symbols.constant_by_name(table)?,
        };
        let (entry, at) = match label {
            Some(l) => (labels.value(l)?, i),
            None if tokens.get(i + 1) == Some(&"[") && tokens.get(i + 3) == Some(&"]") => {
                (tokens.get(i + 2)?.parse().ok()?, i + 3)
            }
            None => return None,
        };
        let c = self.constants.get(&(scope.name(), instance))?;
        Some((at, c.name.clone(), *c.values.get(entry as usize)?))
    }

    /// Follows each `bcon(scope 0xNNNN, i)` with its value, and its label as a tooltip.
    fn annotate_constants(&self, html: &str) -> String {
        let mut out = String::new();
        let mut rest = html;
        while let Some(i) = rest.find("bcon(") {
            let Some(len) = rest[i..].find(')') else { break };
            out.push_str(&rest[..i]);
            let whole = &rest[i..=i + len];
            let inner = &rest[i + 5..i + len];
            rest = &rest[i + len + 1..];
            let found = inner.split_once(", ").and_then(|(table, index)| {
                let (scope, id) = table.split_once(' ')?;
                let id = u16::from_str_radix(id.strip_prefix("0x")?, 16).ok()?;
                let index: usize = index.parse().ok()?;
                let c = self.constants.get(&(scope, id))?;
                Some((c, *c.values.get(index)?, c.labels.get(index)))
            });
            match found {
                Some((c, value, label)) => {
                    let mut tip = c.name.clone();
                    if let Some(l) = label.filter(|l| !l.is_empty()) {
                        tip = format!("{tip}: {l}");
                    }
                    write!(
                        out,
                        "<span title=\"{}\">{whole}</span><span class=\"val\">={value}</span>",
                        esc(&tip)
                    )
                    .unwrap();
                }
                None => out.push_str(whole),
            }
        }
        out.push_str(rest);
        out
    }
}

fn is_label(s: &str) -> bool {
    s.len() > 1 && s.starts_with('n') && s[1..].bytes().all(|c| c.is_ascii_digit())
}

fn is_word(s: &str) -> bool {
    s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

/// Splits into words (letters, digits, `_`, `.`), runs of spaces, `->` and single characters.
fn tokenize(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let class = |c: u8| {
            if c.is_ascii_alphanumeric() || c == b'_' || c == b'.' {
                0
            } else if c == b' ' {
                1
            } else {
                2
            }
        };
        let c = class(bytes[i]);
        let mut j = i + 1;
        if bytes[i] == b'"' {
            while j < bytes.len() && bytes[j] != b'"' {
                j += if bytes[j] == b'\\' { 2 } else { 1 };
            }
            j = (j + 1).min(bytes.len());
        } else if s[i..].starts_with("->") {
            j = i + 2;
        } else if c != 2 {
            while j < bytes.len() && class(bytes[j]) == c {
                j += 1;
            }
        }
        out.push(&s[i..j]);
        i = j;
    }
    out
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn document(title: &str, nav: &str, body: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>{STYLE}</style></head>
<body>{nav}<main>{body}</main></body></html>
"#,
        title = esc(title),
        nav = if nav.is_empty() {
            String::new()
        } else {
            format!("<nav>{nav}</nav>")
        },
    )
}

const STYLE: &str = r#"
:root { --bg: #fbfaf8; --fg: #1f2328; --dim: #6e7781; --line: #d8dee4; --code: #f3f1ed;
  --link: #0b62c4; --op: #8a3ffc; --arg: #9a6700; --label: #1a7f37; --exit: #cf222e; --comment: #57606a; }
@media (prefers-color-scheme: dark) { :root { --bg: #16181c; --fg: #e6edf3; --dim: #8b949e; --line: #30363d;
  --code: #1e2228; --link: #58a6ff; --op: #c297ff; --arg: #e3b341; --label: #56d364; --exit: #ff7b72; --comment: #8b949e; } }
* { box-sizing: border-box; }
body { margin: 0; background: var(--bg); color: var(--fg); font: 15px/1.5 system-ui, sans-serif; display: flex; }
nav { position: sticky; top: 0; height: 100vh; overflow-y: auto; width: 280px; flex: none; padding: 16px;
  border-right: 1px solid var(--line); font-size: 13px; }
nav h3 { margin: 12px 0 4px; font-size: 13px; text-transform: uppercase; letter-spacing: .04em; }
nav ul { list-style: none; margin: 0; padding: 0; }
nav li { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
main { flex: 1; min-width: 0; padding: 16px 24px 80vh; }
a { color: var(--link); text-decoration: none; } a:hover { text-decoration: underline; }
.dim { color: var(--dim); } .missing { color: var(--exit); }
table { border-collapse: collapse; margin: 8px 0 24px; font-size: 14px; }
th, td { text-align: left; padding: 4px 12px 4px 0; border-bottom: 1px solid var(--line); vertical-align: top; }
section { margin: 24px 0 32px; scroll-margin-top: 8px; }
section h3 { margin: 0 0 4px; font-size: 16px; }
.callers { margin: 0 0 6px; font-size: 13px; color: var(--dim); }
pre { background: var(--code); padding: 12px 16px; border-radius: 6px; overflow-x: auto; font: 13px/1.45 ui-monospace, Consolas, monospace; margin: 0; }
.op { color: var(--op); font-weight: 600; } .arg { color: var(--arg); } .label { color: var(--label); scroll-margin-top: 40vh; }
a.target { color: var(--label); } .exit { color: var(--exit); } .val { color: var(--dim); font-size: 11px; margin-left: 2px; } .comment { color: var(--comment); font-style: italic; }
:target { background: color-mix(in srgb, var(--link) 18%, transparent); }
@media (max-width: 800px) { body { display: block; } nav { position: static; height: auto; width: auto; border: 0; } main { padding: 16px; } }
"#;
