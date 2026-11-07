//! `plumb survey decompile`: decompiles every BHAV in the corpus to Sima and measures the
//! output: jumps structured code can't express, anchors, copied tails, unsupported trees.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ::sima::library::{Library, LibraryFile};
use anyhow::Result;
use plumb_core::{Package, TypeId};
use plumb_resources::Bhav;
use plumb_source::PackageSymbols;
use rayon::prelude::*;
use simantics_asm::symbols::Scope;

use super::{Histogram, merge_hist};
use crate::commands::sima;
use crate::config::Config;
use crate::corpus::{self, PackageFile};

const MAX_EXAMPLES: usize = 60;

/// Annotations the survey decompiles with; without them, the shipped `library/` beside the
/// configuration file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Annotations {
    /// Every tree of a package declared with a new name, parameter names and its results.
    Synthetic,
}

#[derive(Debug, Default, serde::Serialize)]
pub struct Stats {
    pub trees: usize,
    pub nodes: usize,
    pub panics: usize,
    /// Trees whose Sima, lowered again, doesn't run the same nodes.
    pub mismatches: usize,
    /// Packages and resources that couldn't be read.
    pub skipped: Vec<String>,
    /// Trees whose printed Sima doesn't parse back to the same function.
    pub parse_errors: usize,
    /// Trees whose printed Sima formats to text without its comments, or that formats again
    /// to other text.
    pub format_errors: usize,
    /// Nodes whose comments no statement can show, and the trees with any.
    pub uncommented: usize,
    pub trees_uncommented: usize,
    /// Variables: def–use webs of temps and locals.
    pub variables: usize,
    /// Locals declared with `let`, and the trees with any.
    pub lets: usize,
    pub trees_with_lets: usize,
    /// `match` statements, and the trees with any.
    pub matches: usize,
    pub trees_with_matches: usize,
    /// `for` loops over objects.
    pub fors: usize,
    /// Stores into locals nothing reads, left out.
    pub dead_stores: usize,
    /// Functions returning results in temps.
    pub results: usize,
    /// Calls whose results go to new variables.
    pub let_calls: usize,
    /// Copies of the stack object or a parameter read as the original.
    pub propagated: usize,
    /// Primitives as assignments, `x = prim(…)`.
    pub assigned_prims: usize,
    /// `chance(p%)` tests.
    pub chances: usize,
    /// Fused steps split into a step and a comparison.
    pub steps: usize,
    /// Temps and locals that hold more than one variable in a tree.
    pub split_slots: usize,
    /// Temp and local tokens in node expressions without a variable: slots past the tree's count, or code after a
    /// node that always raises an error.
    pub unwebbed: usize,
    /// Trees whose source map leaves a live node without a span, or whose tokens overlap.
    pub map_errors: usize,
    /// Trees whose Sima doesn't compile to a tree that does the same.
    pub round_trip_errors: usize,
    /// Nodes of the compiled trees.
    pub compiled_nodes: usize,
    /// The first words of each round-trip failure → trees.
    pub round_trip_kinds: BTreeMap<String, usize>,
    pub empty: usize,
    pub switch: usize,
    pub unreachable_nodes: usize,
    pub copied_nodes: usize,
    pub anchored_trees: usize,
    pub anchors: usize,
    pub trees_with_gotos: usize,
    pub gotos: usize,
    pub trees_with_labelled: usize,
    pub labelled: usize,
    pub trees_with_block_breaks: usize,
    pub block_breaks: usize,
    pub text_bytes: usize,
    /// Gotos per tree → trees.
    pub goto_hist: Histogram,
    pub examples: Vec<String>,
    /// Declarations the decompiled trees follow, of themselves and their callees.
    pub declarations: usize,
    /// Declarations they don't, as not describing the tree.
    pub stale_declarations: usize,
    /// Problems in the library files.
    pub library_problems: usize,
    /// Nodes read as calls of `#[inline]` wrappers.
    pub wrapper_calls: usize,
    /// Variables `let` declares with a type.
    pub typed_variables: usize,
    /// Variables left untyped because their types disagree.
    pub type_conflicts: usize,
    /// Attributes of typed objects printed by field name.
    pub fields: usize,
    /// Literals printed as enum variants.
    pub variants: usize,
    /// BCON entries printed as an enum's variants or a table's fields.
    pub bcon_names: usize,
    /// Run Tree by Name nodes printed as method calls.
    pub methods: usize,
    /// Method calls passing arguments.
    pub method_args: usize,
    /// Method calls that push their tree: `await o.m()`.
    pub method_awaits: usize,
    /// Calls whose results bind in `if let`.
    pub if_lets: usize,
    /// Loops whose objects take their type from the methods called on them.
    pub method_typed: usize,
    /// The trees with the most gotos.
    pub most_gotos: Vec<(usize, String)>,
    /// The trees that took longest to decompile and check, in milliseconds, with their nodes.
    pub slowest: Vec<(f64, usize, String)>,
    /// Gotos into irreducible regions, out of loops, and forward.
    pub goto_kinds: [usize; 3],
    /// Gotos by the nodes their target dominates: 1, 2–3, 4–7, 8–15, more.
    pub goto_sizes: [usize; 5],
    /// Gotos whose target dominates an anchored node.
    pub anchored_gotos: usize,
    /// Trees with gotos by content: gotos of each kind, and where one copy is.
    #[serde(skip)]
    pub goto_trees: HashMap<u64, ([usize; 3], String)>,
}

impl Stats {
    fn merge(&mut self, o: Self) {
        self.trees += o.trees;
        self.nodes += o.nodes;
        self.panics += o.panics;
        self.mismatches += o.mismatches;
        self.skipped.extend(o.skipped);
        self.parse_errors += o.parse_errors;
        self.format_errors += o.format_errors;
        self.uncommented += o.uncommented;
        self.trees_uncommented += o.trees_uncommented;
        self.map_errors += o.map_errors;
        self.variables += o.variables;
        self.lets += o.lets;
        self.trees_with_lets += o.trees_with_lets;
        self.matches += o.matches;
        self.trees_with_matches += o.trees_with_matches;
        self.fors += o.fors;
        self.dead_stores += o.dead_stores;
        self.results += o.results;
        self.let_calls += o.let_calls;
        self.propagated += o.propagated;
        self.assigned_prims += o.assigned_prims;
        self.chances += o.chances;
        self.steps += o.steps;
        self.split_slots += o.split_slots;
        self.unwebbed += o.unwebbed;
        self.round_trip_errors += o.round_trip_errors;
        self.compiled_nodes += o.compiled_nodes;
        merge_hist(&mut self.round_trip_kinds, o.round_trip_kinds);
        self.empty += o.empty;
        self.switch += o.switch;
        self.unreachable_nodes += o.unreachable_nodes;
        self.copied_nodes += o.copied_nodes;
        self.anchored_trees += o.anchored_trees;
        self.anchors += o.anchors;
        self.trees_with_gotos += o.trees_with_gotos;
        self.gotos += o.gotos;
        self.trees_with_labelled += o.trees_with_labelled;
        self.labelled += o.labelled;
        self.trees_with_block_breaks += o.trees_with_block_breaks;
        self.block_breaks += o.block_breaks;
        self.text_bytes += o.text_bytes;
        merge_hist(&mut self.goto_hist, o.goto_hist);
        for e in o.examples {
            if self.examples.len() < MAX_EXAMPLES {
                self.examples.push(e);
            }
        }
        self.most_gotos.extend(o.most_gotos);
        self.most_gotos.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
        self.most_gotos.truncate(MAX_EXAMPLES);
        self.slowest.extend(o.slowest);
        keep_slowest(&mut self.slowest);
        for k in 0..3 {
            self.goto_kinds[k] += o.goto_kinds[k];
        }
        for k in 0..5 {
            self.goto_sizes[k] += o.goto_sizes[k];
        }
        self.anchored_gotos += o.anchored_gotos;
        self.declarations += o.declarations;
        self.stale_declarations += o.stale_declarations;
        self.library_problems += o.library_problems;
        self.wrapper_calls += o.wrapper_calls;
        self.typed_variables += o.typed_variables;
        self.type_conflicts += o.type_conflicts;
        self.fields += o.fields;
        self.variants += o.variants;
        self.bcon_names += o.bcon_names;
        self.methods += o.methods;
        self.if_lets += o.if_lets;
        self.method_args += o.method_args;
        self.method_awaits += o.method_awaits;
        self.method_typed += o.method_typed;
        for (h, t) in o.goto_trees {
            self.goto_trees.entry(h).or_insert(t);
        }
    }
}

pub fn run(config: &Config, out_dir: &Path, annotations: Option<Annotations>) -> Result<()> {
    let started = Instant::now();
    let files = corpus::collect(config);
    let mut install = Stats::default();
    let shipped = match annotations {
        Some(_) => None,
        None => {
            let folder = config.path.parent().map(|d| d.join("library")).unwrap_or_default();
            let library = Library::load(&[folder]);
            let game = Package::open(config.objects_package()?)?;
            let names: HashMap<String, u32> = PackageSymbols::new(&game)
                .semiglobals()
                .into_iter()
                .flat_map(|(g, n)| {
                    let squeezed: String = n.chars().filter(char::is_ascii_alphanumeric).collect();
                    [(n, g), (squeezed, g)]
                })
                .collect();
            let d = library.resolve(&|n| names.get(n).copied());
            install.library_problems += library.problems().count() + d.problems.len();
            for p in library.problems().chain(&d.problems).take(3) {
                install
                    .examples
                    .push(format!("library: {} line {}: {}", p.path.display(), p.line, p.message));
            }
            Some(Arc::new(d))
        }
    };
    // Panics are counted; keep their messages out of the report's way.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let per_source: Vec<(String, Stats)> = files
        .par_iter()
        .map(|f| (f.source.clone(), survey_package(f, annotations, shipped.as_ref())))
        .collect();
    std::panic::set_hook(hook);
    let mut downloads = Stats::default();
    for (source, stats) in per_source {
        if source == "Downloads" {
            &mut downloads
        } else {
            &mut install
        }
        .merge(stats);
    }
    std::fs::create_dir_all(out_dir)?;
    let json = serde_json::json!({ "install": install, "downloads": downloads });
    std::fs::write(out_dir.join("decompile.json"), serde_json::to_string_pretty(&json)?)?;
    let skipped = [install.skipped.as_slice(), &downloads.skipped].concat();
    let md = report(&install, &downloads, started.elapsed().as_secs_f64()) + &super::skipped_section(&skipped);
    std::fs::write(out_dir.join("decompile.md"), &md)?;
    println!("{md}");
    super::verdict(&skipped, install.mismatches + downloads.mismatches)
}

fn survey_package(
    file: &PackageFile,
    annotations: Option<Annotations>,
    shipped: Option<&Arc<::sima::library::Declarations>>,
) -> Stats {
    let mut stats = Stats::default();
    let package = match Package::open(&file.path) {
        Ok(package) => package,
        Err(e) => {
            stats.skipped.push(super::unreadable(file, None, e));
            return stats;
        }
    };
    let symbols = PackageSymbols::new(&package);
    let results = sima::package_results(&package, &symbols);
    let synthetic = annotations.map(|Annotations::Synthetic| {
        let text = synthetic_library(&package, &symbols, &results);
        let library = Library {
            files: vec![LibraryFile::parse(Path::new("synthetic.sima"), 0, &text)],
        };
        let d = library.resolve(&|_| None);
        let lens = bcon_lens(&package);
        let stale = d.stale_bcons(&|g, i| lens.get(&(g, i)).copied());
        stats.library_problems += library.problems().count() + d.problems.len() + stale.len();
        for p in library.problems().chain(&d.problems).chain(&stale).take(3) {
            stats.examples.push(format!(
                "library: {} line {}: {}",
                file.relative_path(),
                p.line,
                p.message
            ));
        }
        Arc::new(d)
    });
    let declarations = synthetic.or_else(|| shipped.cloned());
    let types = sima::package_types(&symbols, declarations.as_deref());
    for entry in package.entries_of_type(TypeId::BHAV) {
        let data = match package.read(entry) {
            Ok(data) => data,
            Err(e) => {
                stats.skipped.push(super::unreadable(file, Some(&entry.key), e));
                continue;
            }
        };
        let Ok(bhav) = Bhav::parse(&data) else { continue };
        let at = || format!("{} {} {}", file.source, file.relative_path(), entry.key);
        stats.trees += 1;
        stats.nodes += bhav.nodes.len();
        let tree_started = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut with = sima::With {
                results: Some(results.clone()),
                declarations: declarations.clone(),
                annotations: Default::default(),
                types: Some(types.clone()),
            };
            if annotations == Some(Annotations::Synthetic) {
                let first = sima::decompile_checked(&package, &symbols, entry.key, &bhav, false, &with);
                let object = synthetic_object(&symbols, entry.key.group, entry.key.instance);
                with.annotations = synthetic_types(&first.1, object);
            }
            sima::decompile_checked(&package, &symbols, entry.key, &bhav, true, &with)
        }));
        stats
            .slowest
            .push((tree_started.elapsed().as_secs_f64() * 1000.0, bhav.nodes.len(), at()));
        if stats.slowest.len() > 4 * MAX_EXAMPLES {
            keep_slowest(&mut stats.slowest);
        }
        let Ok((text, d, checks)) = result else {
            stats.panics += 1;
            stats.examples.push(format!("panic: {}", at()));
            continue;
        };
        if let Err(e) = checks.parse {
            stats.parse_errors += 1;
            stats.examples.push(format!("parse: {}: {e}", at()));
        }
        stats.uncommented += checks.uncommented;
        stats.trees_uncommented += usize::from(checks.uncommented > 0);
        if let Err(e) = checks.format {
            stats.format_errors += 1;
            if stats.format_errors <= 3 {
                stats.examples.push(format!("format: {}: {e}", at()));
            }
        }
        if let Err(e) = map_check(&text, &d) {
            stats.map_errors += 1;
            stats.examples.push(format!("map: {}: {e}", at()));
        }
        let webs: std::collections::BTreeSet<_> = d.webs.iter().map(|(&(_, k, i), &w)| (k, i, w)).collect();
        let slots: std::collections::BTreeSet<_> = webs.iter().map(|&(k, i, _)| (k, i)).collect();
        stats.variables += webs.len();
        stats.lets += d.function.vars.len();
        stats.trees_with_lets += usize::from(!d.function.vars.is_empty());
        stats.matches += d.stats.matches;
        stats.trees_with_matches += usize::from(d.stats.matches > 0);
        stats.fors += d.stats.fors;
        stats.dead_stores += d.stats.dead_stores;
        stats.results += usize::from(d.stats.results);
        stats.let_calls += d.stats.let_calls;
        stats.propagated += d.stats.propagated;
        stats.assigned_prims += d.stats.assigned_prims;
        stats.chances += d.stats.chances;
        stats.steps += d.stats.steps;
        stats.wrapper_calls += d.stats.wrappers;
        stats.split_slots += webs.len() - slots.len();
        let unwebbed = text
            .tokens
            .iter()
            .filter(|t| {
                matches!(
                    t.refers,
                    Some(::sima::print::Ref::Slot {
                        kind: ::sima::print::SlotKind::Temp | ::sima::print::SlotKind::Local,
                        def: None,
                        ..
                    })
                ) && text.spans.iter().any(|s| s.start <= t.start && t.end <= s.end)
            })
            .count();
        stats.unwebbed += unwebbed;
        stats.compiled_nodes += checks.nodes;
        if let Err(e) = checks.compile {
            stats.round_trip_errors += 1;
            let kind: String = e
                .split(|c: char| c.is_ascii_digit() || c == '`')
                .next()
                .unwrap_or_default()
                .trim()
                .to_owned();
            let n = stats.round_trip_kinds.entry(kind).or_default();
            *n += 1;
            if *n <= 3 {
                stats.examples.push(format!("round trip: {}: {e}", at()));
            }
        }
        stats.typed_variables += d.function.vars.iter().filter(|v| v.ty.is_some()).count();
        stats.type_conflicts += d.type_conflicts.len();
        stats.fields += text
            .tokens
            .iter()
            .filter(|t| {
                matches!(
                    t.refers,
                    Some(::sima::print::Ref::Field {
                        owner: 0x00..=0x02 | 0x05,
                        ..
                    })
                ) && !text.text[t.start as usize..t.end as usize].contains("attr")
            })
            .count();
        stats.variants += text
            .tokens
            .iter()
            .filter(|t| matches!(t.refers, Some(::sima::print::Ref::Variant { .. })))
            .count();
        let methods = text
            .tokens
            .iter()
            .filter(|t| t.kind == ::sima::print::TokenKind::Call && text.text[..t.start as usize].ends_with('.'));
        for t in methods {
            stats.methods += 1;
            let after = &text.text[t.end as usize..];
            if !after.starts_with("()") && !after.starts_with("(me)") {
                stats.method_args += 1;
            }
            let receiver =
                text.text[..t.start as usize - 1].trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');
            if receiver.ends_with("await ") {
                stats.method_awaits += 1;
            }
        }
        stats.if_lets += text.text.matches("if let Some(").count();
        stats.method_typed += text.text.matches(": Dyn in objects(").count();
        stats.bcon_names += text
            .tokens
            .iter()
            .filter(|t| {
                matches!(t.refers, Some(::sima::print::Ref::Bcon { .. }))
                    && ["Bcon", "Tab"]
                        .iter()
                        .any(|p| text.text[t.start as usize..t.end as usize].starts_with(p))
            })
            .count();
        for (tree, decl) in &d.declarations {
            match decl {
                Ok(_) => stats.declarations += 1,
                Err(why) => {
                    stats.stale_declarations += 1;
                    stats
                        .examples
                        .push(format!("declaration of 0x{tree:04X}: {}: {why}", at()));
                }
            }
        }
        if let Err(e) = &d.check {
            stats.mismatches += 1;
            stats.examples.push(format!("mismatch: {}: {e}", at()));
        }
        let s = d.stats;
        stats.text_bytes += text.text.len();
        stats.empty += s.empty as usize;
        stats.switch += s.switch as usize;
        stats.unreachable_nodes += s.unreachable;
        stats.copied_nodes += s.copies;
        stats.anchors += s.anchors;
        stats.anchored_trees += (s.anchors > 0) as usize;
        stats.gotos += s.gotos;
        stats.trees_with_gotos += (s.gotos > 0) as usize;
        stats.labelled += s.labelled;
        stats.trees_with_labelled += (s.labelled > 0) as usize;
        stats.block_breaks += s.block_breaks;
        stats.trees_with_block_breaks += (s.block_breaks > 0) as usize;
        *stats.goto_hist.entry(s.gotos as u32).or_default() += 1;
        if s.gotos > 0 {
            stats.most_gotos.push((s.gotos, at()));
            let mut h = std::hash::DefaultHasher::new();
            data.hash(&mut h);
            stats
                .goto_trees
                .entry(h.finish())
                .or_insert_with(|| (s.goto_kinds, at()));
        }
        for k in 0..3 {
            stats.goto_kinds[k] += s.goto_kinds[k];
        }
        for k in 0..5 {
            stats.goto_sizes[k] += s.goto_sizes[k];
        }
        stats.anchored_gotos += s.anchored_gotos;
    }
    stats.most_gotos.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    stats.most_gotos.truncate(MAX_EXAMPLES);
    keep_slowest(&mut stats.slowest);
    stats
}

fn keep_slowest(slowest: &mut Vec<(f64, usize, String)>) {
    slowest.sort_by(|a, b| b.0.total_cmp(&a.0));
    slowest.truncate(MAX_EXAMPLES);
}

/// The object type the synthetic library gives a tree's objects: its object's for a private
/// tree, its semi-global's for a semi-global one.
fn synthetic_object(symbols: &PackageSymbols, group: u32, instance: u32) -> Option<String> {
    match Scope::of_tree(instance)? {
        Scope::Private => Some(format!("O{group:08X}")),
        Scope::Semiglobal => ::sima::types::group_type_name(symbols.semiglobal_name(group)?),
        Scope::Global => None,
    }
}

/// Types for the variables of a decompiled tree, made for the test: `L<slot>`, `bool` and `E`
/// in turn for the locals of even slots and `T<temp>` for every temp web, each by its highest node rather than its
/// lowest, so addresses resolve; and `object` for the object of every loop whose web starts at
/// an even node.
fn synthetic_types(d: &sima_decompile::Decompiled, object: Option<String>) -> sima_decompile::Annotations {
    use ::sima::ast::{DefSite, Type};
    use ::sima::print::SlotKind;
    let mut highest: BTreeMap<(SlotKind, u16, DefSite), u16> = BTreeMap::new();
    for (&(n, kind, index), &site) in &d.webs {
        if n == ::sima::print::EXIT || site == DefSite::Entry {
            continue;
        }
        let h = highest.entry((kind, index, site)).or_insert(n);
        *h = (*h).max(n);
    }
    let mut a = sima_decompile::Annotations::default();
    for ((kind, index, _), n) in highest {
        let t = match kind {
            SlotKind::Local if index % 6 == 0 => format!("L{index}"),
            SlotKind::Local if index % 6 == 2 => "bool".to_owned(),
            SlotKind::Local if index % 6 == 4 => "E".to_owned(),
            SlotKind::Temp => format!("T{index}"),
            _ => continue,
        };
        a.types.insert((kind, index, DefSite::Node(n)), Type::Name(t));
    }
    fn loops(b: &::sima::ast::Block, object: &str, a: &mut sima_decompile::Annotations) {
        for s in &b.stmts {
            // Odd loops take their types from the methods they call.
            if let ::sima::ast::StmtKind::For(l) = &s.kind
                && let Some(site) = l.web.0
                && !matches!(site, DefSite::Node(n) if n % 2 == 1)
            {
                a.types
                    .insert((SlotKind::Stack, 0, site), Type::Name(object.to_owned()));
            }
            for inner in s.kind.blocks() {
                loops(inner, object, a);
            }
        }
    }
    if let Some(object) = object {
        loops(&d.function.body, &object, &mut a);
    }
    a
}

/// A library declaring every tree of `package`: each tree's generated binding
/// ([`sima_program::OwnerEnv::binding`]), renamed after its group and ID, with parameters
/// `o: Object`, `local0`, `p2: bool`, `_`, `p4: E`, `p6`, … (the first two clash with names
/// the decompiler makes up) and `me` typed on even IDs, printed as declarations; an object type
/// for each object, its attribute 0 `flag0: bool`; and the literal enum `E`.
/// An interface with a method for each tree name and search that Run Tree by Name nodes of
/// `package` run in the caller's thread or push onto it, the pushed ones `#[effects(yield)]`.
/// Every other method has a result in temp 0, every third
/// declares `me` and every fourth the parameters `x: i16, y: bool, z: E`.
fn synthetic_methods(package: &Package, symbols: &PackageSymbols, out: &mut String) {
    use simantics_asm::prim::Value;
    // Tree name, search, and whether the node pushes the tree.
    let mut found: std::collections::BTreeSet<(String, bool, bool, bool)> = std::collections::BTreeSet::new();
    for entry in package.entries_of_type(TypeId::BHAV) {
        let Ok(data) = package.read(entry) else { continue };
        let Ok(bhav) = Bhav::parse(&data) else { continue };
        let names = symbols.for_tree(entry.key.group, entry.key.instance);
        for node in simantics_ir::Tree::from_bhav(&bhav).nodes {
            let simantics_ir::Op::Prim(p) = &node.op else { continue };
            if p.opcode != 0x1C {
                continue;
            }
            let num = |n: &str| match p.value(n) {
                Some(Value::Num(v)) => Some(*v),
                _ => None,
            };
            let flag = |n: &str| matches!(p.value(n), Some(Value::Flag(true)));
            if !matches!(num("how"), Some(0 | 2)) {
                continue;
            }
            let (Some(index), Some(strings)) = (num("name").and_then(|n| n.checked_sub(1)), num("strings")) else {
                continue;
            };
            let scope = match strings {
                0 => Scope::Private,
                1 => Scope::Global,
                2 => Scope::Semiglobal,
                _ => continue,
            };
            let Some(text) = names.string(scope, 0x12F, index as usize) else {
                continue;
            };
            let push = num("how") == Some(2);
            found.insert((text.to_owned(), !flag("skip_semiglobal"), !flag("skip_global"), push));
        }
    }
    // A tree name some nodes run and others push gets the method that runs it.
    let run: std::collections::BTreeSet<(String, bool, bool)> = found
        .iter()
        .filter(|f| !f.3)
        .map(|(t, s, g, _)| (t.clone(), *s, *g))
        .collect();
    found.retain(|(t, s, g, push)| !push || !run.contains(&(t.clone(), *s, *g)));
    if found.is_empty() {
        return;
    }
    writeln!(out, "interface Dyn {{").unwrap();
    for (k, (text, semiglobal, global, push)) in found.iter().enumerate() {
        let mut scopes = String::from(", private");
        if *semiglobal {
            scopes.push_str(", semiglobal");
        }
        if *global {
            scopes.push_str(", global");
        }
        let results = if k % 2 == 1 { "i16" } else { "bool" };
        let me = (k % 3 == 0).then_some("me: Person");
        let params = (k % 4 == 0).then_some("x: i16, y: bool, z: E");
        let params: Vec<&str> = me.into_iter().chain(params).collect();
        let params = params.join(", ");
        let name = ::sima::print::quote(text.as_bytes());
        let effects = if *push { "#[effects(yield)]\n    " } else { "" };
        writeln!(
            out,
            "    {effects}#[tree_name({name}{scopes})]\n    fn m{k}({params}) -> {results};"
        )
        .unwrap();
    }
    writeln!(out, "}}").unwrap();
}

/// The entry count of every BCON of `package`, by group and instance.
fn bcon_lens(package: &Package) -> HashMap<(u32, u16), usize> {
    package
        .entries_of_type(TypeId::BCON)
        .filter_map(|e| {
            let instance = u16::try_from(e.key.instance).ok()?;
            let bcon = plumb_resources::Bcon::parse(&package.read(e).ok()?).ok()?;
            Some(((e.key.group, instance), bcon.values.len()))
        })
        .collect()
}

/// An enum and a table over every BCON of `package`: the enum names the first half of its
/// entries, every third with `@ n`, and the table has a column indexed by the enum over the
/// second half and a field for an odd entry left.
fn synthetic_bcons(package: &Package, out: &mut String) {
    let mut lens: Vec<_> = bcon_lens(package).into_iter().collect();
    lens.sort_unstable();
    for ((group, instance), n) in lens {
        let n = n.min(0x7FFF);
        let name = format!("{group:08X}_{instance:04X}");
        let k = n / 2;
        let attr = format!("#[bcon(0x{group:08X}, 0x{instance:04X})]");
        if k > 0 {
            let variants: Vec<String> = (0..k)
                .map(|e| {
                    if e % 3 == 0 {
                        format!("V{e} @ {e}")
                    } else {
                        format!("V{e}")
                    }
                })
                .collect();
            writeln!(out, "{attr}\nenum Bcon{name} {{ {} }}", variants.join(", ")).unwrap();
            let last = if n % 2 == 1 { ", last: i16" } else { "" };
            writeln!(out, "{attr}\ntable Tab{name} {{ col: [i16; Bcon{name}] @ {k}{last} }}").unwrap();
        } else if n == 1 {
            writeln!(out, "{attr}\ntable Tab{name} {{ only: i16 }}").unwrap();
        }
    }
}

/// `#[inline]` wrappers of the package's most frequent primitives, one per primitive: its
/// first number a parameter where it has one.
fn synthetic_wrappers(package: &Package, out: &mut String) {
    let mut counts: HashMap<String, (usize, bool)> = HashMap::new();
    for entry in package.entries_of_type(TypeId::BHAV) {
        let Ok(data) = package.read(entry) else { continue };
        let Ok(bhav) = Bhav::parse(&data) else { continue };
        let tree = simantics_ir::Tree::from_bhav(&bhav);
        for n in &tree.nodes {
            let simantics_ir::Op::Prim(p) = &n.op else { continue };
            let Some(m) = simantics_asm::mnemonic::name(p.opcode) else {
                continue;
            };
            let text = format!("{m}{}", p.args_read(simantics_asm::Context::empty()));
            let yields = simantics_ir::effects(n, None).yields;
            counts.entry(text).or_insert((0, yields)).0 += 1;
        }
    }
    let mut common: Vec<(String, (usize, bool))> = counts.into_iter().filter(|(_, (n, _))| *n >= 2).collect();
    common.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.0.cmp(&b.0)));
    let mut seen = std::collections::HashSet::new();
    let mut k = 0;
    for (text, (_, yields)) in common {
        let name = text[..text.find('(').unwrap_or(text.len())].to_owned();
        if k == 6 || !seen.insert(name) {
            continue;
        }
        // The first `: <digits>` argument becomes the parameter.
        let hole = text.match_indices(": ").find_map(|(i, _)| {
            let rest = &text[i + 2..];
            let d = rest.bytes().take_while(u8::is_ascii_digit).count();
            (d > 0 && matches!(rest.as_bytes().get(d), Some(b',' | b')'))).then_some((i + 2, i + 2 + d))
        });
        let (params, body) = match hole {
            Some((a, b)) => ("n: i16", format!("{}n{}", &text[..a], &text[b..])),
            None => ("", text.clone()),
        };
        let wait = if yields { "await " } else { "" };
        let item = format!("#[inline]\nfn wrap{k}({params}) {{\n    {wait}{body};\n}}\n");
        if LibraryFile::parse(Path::new("w.sima"), 0, &item).problems.is_empty() {
            out.push_str(&item);
            k += 1;
        }
    }
}

fn synthetic_library(package: &Package, symbols: &PackageSymbols, results: &Arc<sima_program::Results>) -> String {
    let mut groups: BTreeMap<u32, Vec<u16>> = BTreeMap::new();
    for entry in package.entries_of_type(TypeId::BHAV) {
        let (group, instance) = (entry.key.group, entry.key.instance);
        let Ok(id) = u16::try_from(instance) else { continue };
        let global = Scope::of_tree(instance) == Some(Scope::Global);
        if Scope::of_tree(instance).is_none() || global != (group == plumb_core::GLOBAL_GROUP) {
            continue;
        }
        groups.entry(group).or_default().push(id);
    }
    let mut out = String::from("enum E { A, B, C, D, Minus = -1 }\n");
    synthetic_bcons(package, &mut out);
    synthetic_methods(package, symbols, &mut out);
    synthetic_wrappers(package, &mut out);
    for (&group, trees) in &groups {
        if trees
            .iter()
            .any(|&t| Scope::of_tree(u32::from(t)) == Some(Scope::Private))
        {
            let base = symbols
                .semiglobal_of(group)
                .and_then(|g| symbols.semiglobal_name(g))
                .and_then(::sima::types::group_type_name)
                .map_or(String::new(), |b| format!(": {b}"));
            writeln!(
                out,
                "#[group(0x{group:08X})]\nobject O{group:08X}{base} {{ flag0: bool }}"
            )
            .unwrap();
        }
    }
    for (group, mut trees) in groups {
        trees.sort_unstable();
        trees.dedup();
        let global = group == plumb_core::GLOBAL_GROUP;
        let indent = if global { "" } else { "    " };
        if !global {
            writeln!(out, "#[group(0x{group:08X})]\nimpl G{group:08X} {{").unwrap();
        }
        for id in trees {
            let env =
                sima_program::OwnerEnv::for_tree(package, symbols, group, u32::from(id)).with_results(results.clone());
            let Some(mut d) = env.binding(id, &|t, b| sima_decompile::tree_uses_me(t, b, &env)) else {
                continue;
            };
            d.name = format!("d{group:08x}_{id:04x}");
            d.doc = Some(format!("Tree 0x{id:04X}."));
            for (i, p) in d.params.iter_mut().enumerate() {
                match i {
                    0 => p.ty = ::sima::ast::Type::Name("Object".to_owned()),
                    2 => p.ty = ::sima::ast::Type::Name("bool".to_owned()),
                    4 => p.ty = ::sima::ast::Type::Name("E".to_owned()),
                    _ => {}
                }
                p.name = match i {
                    0 => Some("o".to_owned()),
                    1 => Some("local0".to_owned()),
                    i if i % 2 == 1 => None,
                    i => Some(format!("p{i}")),
                };
            }
            if id % 2 == 0 {
                let me = synthetic_object(symbols, group, u32::from(id))
                    .filter(|_| Scope::of_tree(u32::from(id)) == Some(Scope::Private))
                    .unwrap_or_else(|| "Person".to_owned());
                d.me = Some(Some(::sima::ast::Type::Name(me)));
            }
            out.push_str(&d.item(indent));
        }
        if !global {
            writeln!(out, "}}").unwrap();
        }
    }
    out
}

fn distinct_gotos(s: &Stats) -> usize {
    s.goto_trees.values().map(|(k, _)| k.iter().sum::<usize>()).sum()
}

fn sizes(s: &Stats) -> String {
    s.goto_sizes.map(|n| n.to_string()).join(", ")
}

/// Every node the function runs has a span, and the tokens are in order without overlaps.
fn map_check(p: &::sima::print::Printed, d: &sima_decompile::Decompiled) -> Result<(), String> {
    if d.stats.empty {
        return Ok(());
    }
    let mut spanned = vec![false; d.stats.nodes];
    for s in &p.spans {
        spanned[s.node as usize] = true;
    }
    for &n in d.dropped.iter().chain(&d.dead) {
        spanned[n as usize] = true;
    }
    if let Some(n) = spanned.iter().position(|&s| !s) {
        return Err(format!("node {n} has no span"));
    }
    if p.tokens.windows(2).any(|w| w[0].end > w[1].start) || p.spans.windows(2).any(|w| w[0].end > w[1].start) {
        return Err("tokens or spans overlap".to_owned());
    }
    Ok(())
}

fn report(install: &Stats, downloads: &Stats, seconds: f64) -> String {
    let mut md = String::new();
    let w = &mut md;
    writeln!(w, "# Decompile survey\n").unwrap();
    writeln!(w, "Every BHAV decompiled to Sima: structured code checked against the tree's live edges, then locals as variables, printed and parsed back, and compiled and compared with the original. Took {seconds:.1} s.\n").unwrap();
    writeln!(w, "| | Install | Downloads |\n|---|---:|---:|").unwrap();
    let share = |n: usize, of: usize| format!("{n} ({:.1}%)", 100.0 * n as f64 / of.max(1) as f64);
    let rows: [(&str, String, String); 58] = [
        ("Trees", install.trees.to_string(), downloads.trees.to_string()),
        (
            "Declarations followed",
            install.declarations.to_string(),
            downloads.declarations.to_string(),
        ),
        (
            "Declarations not followed",
            install.stale_declarations.to_string(),
            downloads.stale_declarations.to_string(),
        ),
        (
            "Library problems",
            install.library_problems.to_string(),
            downloads.library_problems.to_string(),
        ),
        (
            "Nodes read as wrapper calls",
            install.wrapper_calls.to_string(),
            downloads.wrapper_calls.to_string(),
        ),
        (
            "Typed variables",
            install.typed_variables.to_string(),
            downloads.typed_variables.to_string(),
        ),
        (
            "Variables with conflicting types",
            install.type_conflicts.to_string(),
            downloads.type_conflicts.to_string(),
        ),
        (
            "Attributes of typed objects by field name",
            install.fields.to_string(),
            downloads.fields.to_string(),
        ),
        (
            "Literals as enum variants",
            install.variants.to_string(),
            downloads.variants.to_string(),
        ),
        (
            "Constants as variants or table fields",
            install.bcon_names.to_string(),
            downloads.bcon_names.to_string(),
        ),
        (
            "Run Tree by Name as method calls",
            install.methods.to_string(),
            downloads.methods.to_string(),
        ),
        (
            "Method calls that push their tree, `await`",
            install.method_awaits.to_string(),
            downloads.method_awaits.to_string(),
        ),
        (
            "Method calls with arguments",
            install.method_args.to_string(),
            downloads.method_args.to_string(),
        ),
        (
            "`if let` over calls",
            install.if_lets.to_string(),
            downloads.if_lets.to_string(),
        ),
        (
            "Loop objects typed by their methods",
            install.method_typed.to_string(),
            downloads.method_typed.to_string(),
        ),
        ("Nodes", install.nodes.to_string(), downloads.nodes.to_string()),
        ("Panics", install.panics.to_string(), downloads.panics.to_string()),
        (
            "Control-flow mismatches",
            install.mismatches.to_string(),
            downloads.mismatches.to_string(),
        ),
        (
            "Parse-back failures",
            install.parse_errors.to_string(),
            downloads.parse_errors.to_string(),
        ),
        (
            "Source-map failures",
            install.map_errors.to_string(),
            downloads.map_errors.to_string(),
        ),
        (
            "Format failures",
            install.format_errors.to_string(),
            downloads.format_errors.to_string(),
        ),
        (
            "Nodes whose comments no statement can show (trees)",
            format!("{} ({})", install.uncommented, install.trees_uncommented),
            format!("{} ({})", downloads.uncommented, downloads.trees_uncommented),
        ),
        (
            "Nodes after the round trip",
            share(install.compiled_nodes, install.nodes),
            share(downloads.compiled_nodes, downloads.nodes),
        ),
        (
            "Round-trip failures",
            install.round_trip_errors.to_string(),
            downloads.round_trip_errors.to_string(),
        ),
        (
            "Trees without nodes",
            install.empty.to_string(),
            downloads.empty.to_string(),
        ),
        ("Switch trees", install.switch.to_string(), downloads.switch.to_string()),
        (
            "Trees with gotos",
            share(install.trees_with_gotos, install.trees),
            share(downloads.trees_with_gotos, downloads.trees),
        ),
        ("Gotos", install.gotos.to_string(), downloads.gotos.to_string()),
        (
            "Distinct trees with gotos",
            install.goto_trees.len().to_string(),
            downloads.goto_trees.len().to_string(),
        ),
        (
            "Gotos in distinct trees",
            distinct_gotos(install).to_string(),
            distinct_gotos(downloads).to_string(),
        ),
        (
            "Gotos into irreducible regions",
            install.goto_kinds[0].to_string(),
            downloads.goto_kinds[0].to_string(),
        ),
        (
            "Gotos out of loops",
            install.goto_kinds[1].to_string(),
            downloads.goto_kinds[1].to_string(),
        ),
        (
            "Gotos forward",
            install.goto_kinds[2].to_string(),
            downloads.goto_kinds[2].to_string(),
        ),
        (
            "Gotos whose target dominates 1, 2–3, 4–7, 8–15, more nodes",
            sizes(install),
            sizes(downloads),
        ),
        (
            "Gotos whose target dominates an anchor",
            install.anchored_gotos.to_string(),
            downloads.anchored_gotos.to_string(),
        ),
        (
            "Trees with labelled break/continue of loops",
            share(install.trees_with_labelled, install.trees),
            share(downloads.trees_with_labelled, downloads.trees),
        ),
        (
            "Labelled break/continue of loops",
            install.labelled.to_string(),
            downloads.labelled.to_string(),
        ),
        (
            "Trees with breaks out of labelled blocks",
            share(install.trees_with_block_breaks, install.trees),
            share(downloads.trees_with_block_breaks, downloads.trees),
        ),
        (
            "Breaks out of labelled blocks",
            install.block_breaks.to_string(),
            downloads.block_breaks.to_string(),
        ),
        (
            "Trees with anchors",
            share(install.anchored_trees, install.trees),
            share(downloads.anchored_trees, downloads.trees),
        ),
        ("Anchors", install.anchors.to_string(), downloads.anchors.to_string()),
        (
            "Unreachable nodes",
            share(install.unreachable_nodes, install.nodes),
            share(downloads.unreachable_nodes, downloads.nodes),
        ),
        (
            "Copied tail nodes",
            install.copied_nodes.to_string(),
            downloads.copied_nodes.to_string(),
        ),
        (
            "Variables (temp and local webs)",
            install.variables.to_string(),
            downloads.variables.to_string(),
        ),
        (
            "Locals declared with `let`",
            install.lets.to_string(),
            downloads.lets.to_string(),
        ),
        (
            "Trees with `let`",
            share(install.trees_with_lets, install.trees),
            share(downloads.trees_with_lets, downloads.trees),
        ),
        (
            "`match` statements",
            install.matches.to_string(),
            downloads.matches.to_string(),
        ),
        (
            "Trees with `match`",
            share(install.trees_with_matches, install.trees),
            share(downloads.trees_with_matches, downloads.trees),
        ),
        (
            "`for` loops over objects",
            install.fors.to_string(),
            downloads.fors.to_string(),
        ),
        (
            "Functions with results in temps",
            share(install.results, install.trees),
            share(downloads.results, downloads.trees),
        ),
        (
            "Calls binding their results with `let`",
            install.let_calls.to_string(),
            downloads.let_calls.to_string(),
        ),
        (
            "Copies of the stack object or a parameter propagated",
            install.propagated.to_string(),
            downloads.propagated.to_string(),
        ),
        (
            "Primitives as assignments, `x = prim(…)`",
            install.assigned_prims.to_string(),
            downloads.assigned_prims.to_string(),
        ),
        (
            "`chance(p%)` tests",
            install.chances.to_string(),
            downloads.chances.to_string(),
        ),
        (
            "`x.inc_lt(y)` and `x.dec_gt(y)` split into `x += 1;` and `x < y`",
            install.steps.to_string(),
            downloads.steps.to_string(),
        ),
        (
            "Dead stores left out",
            install.dead_stores.to_string(),
            downloads.dead_stores.to_string(),
        ),
        (
            "Extra variables from reused slots",
            install.split_slots.to_string(),
            downloads.split_slots.to_string(),
        ),
        (
            "Temp and local tokens without a variable (out of range, or after an error)",
            install.unwebbed.to_string(),
            downloads.unwebbed.to_string(),
        ),
    ];
    for (label, a, b) in rows {
        writeln!(w, "| {label} | {a} | {b} |").unwrap();
    }
    for (title, s) in [("Install", install), ("Downloads", downloads)] {
        writeln!(w, "\n## {title}\n").unwrap();
        let hist: Vec<_> = s.goto_hist.iter().map(|(k, v)| format!("{k}: {v}")).collect();
        writeln!(w, "Gotos per tree: {}\n", hist.join(", ")).unwrap();
        if !s.round_trip_kinds.is_empty() {
            writeln!(
                w,
                "Round-trip failures by kind:
"
            )
            .unwrap();
            for (k, n) in &s.round_trip_kinds {
                writeln!(w, "- {n}: {k}").unwrap();
            }
            writeln!(w).unwrap();
        }
        if !s.goto_trees.is_empty() {
            writeln!(
                w,
                "Distinct trees with the most gotos (irreducible, out of loops, forward):\n"
            )
            .unwrap();
            let mut trees: Vec<_> = s.goto_trees.values().collect();
            trees.sort_by(|a, b| b.0.iter().sum::<usize>().cmp(&a.0.iter().sum()).then(a.1.cmp(&b.1)));
            for (k, at) in trees.into_iter().take(MAX_EXAMPLES) {
                writeln!(w, "- {} ({}, {}, {}): {at}", k.iter().sum::<usize>(), k[0], k[1], k[2]).unwrap();
            }
        }
        if !s.slowest.is_empty() {
            writeln!(w, "\nSlowest trees to decompile and check:\n").unwrap();
            for (ms, nodes, at) in &s.slowest {
                writeln!(w, "- {ms:.0} ms, {nodes} nodes: {at}").unwrap();
            }
        }
        if !s.examples.is_empty() {
            writeln!(w, "\nProblems:\n").unwrap();
            for e in &s.examples {
                writeln!(w, "- {e}").unwrap();
            }
        }
    }
    md
}
