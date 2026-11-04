//! `plumb survey flow`: control flow, data flow and call-graph measurements over the unique
//! BHAVs of the install and of the Downloads, to inform the design of a compiler, a
//! structuring decompiler and a partial interpreter.
//!
//! Trees are deduplicated by (group, instance), last copy wins: game packs in release order,
//! with the folders only the newest pack's copy of is read (`Res/Objects` and friends, see
//! `docs/research/r3-resource-loading.md`) taken from the newest pack only; Downloads in path
//! order, overriding the install. Every number marked "approx" in the report rests on
//! simantics-ir's primitive semantics table (implicit temps, stack-object effects, yield and
//! world classes), including the facts it only infers.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use plumb_core::{Package, TypeId, install};
use plumb_resources::Glob;
use plumb_resources::bhav::Bhav;
use rayon::prelude::*;
use simantics_asm::operands::{CallMode, Expr};
use simantics_asm::prim::Value;
use simantics_ir::ir::{self, Op};
use simantics_ir::semantics::{Engine, FalseExit, Push, Slot, World, Write};

use simantics_ir::cfg::{Exit, Graph, Succ, dominators, loops};
use simantics_ir::dataflow::{self, CallSummary, Flow, SlotSet};
use simantics_ir::semantics::Effects;

use super::flow_cfg as cfg;
use crate::config::Config;

const GLOBAL_GROUP: u32 = 0x7FD4_6CD0;
const STACK: u128 = 1 << 127;
const TEMPS: u128 = !STACK;
const MAX_EXAMPLES: usize = 8;
const MAX_TOP: usize = 12;
/// Trees above this size are not structured (recursion depth); none in Maxis data.
const MAX_STRUCTURE_NODES: usize = 4000;

// ---------------------------------------------------------------------------------------------
// Aggregation

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Agg {
    pub counts: BTreeMap<String, u64>,
    pub hists: BTreeMap<String, BTreeMap<i64, u64>>,
    pub examples: BTreeMap<String, Vec<String>>,
    pub top: BTreeMap<String, Vec<(i64, String)>>,
}

impl Agg {
    fn c(&mut self, k: &str, n: u64) {
        if n == 0 {
            self.counts.entry(k.to_owned()).or_default();
            return;
        }
        match self.counts.get_mut(k) {
            Some(v) => *v += n,
            None => {
                self.counts.insert(k.to_owned(), n);
            }
        }
    }

    fn inc(&mut self, k: &str) {
        self.c(k, 1);
    }

    fn h(&mut self, k: &str, v: i64) {
        let h = match self.hists.get_mut(k) {
            Some(h) => h,
            None => self.hists.entry(k.to_owned()).or_default(),
        };
        *h.entry(v).or_default() += 1;
    }

    fn ex(&mut self, k: &str, s: impl FnOnce() -> String) {
        let v = match self.examples.get_mut(k) {
            Some(v) => v,
            None => self.examples.entry(k.to_owned()).or_default(),
        };
        if v.len() < MAX_EXAMPLES {
            v.push(s());
        }
    }

    fn top(&mut self, k: &str, value: i64, s: impl FnOnce() -> String) {
        let v = match self.top.get_mut(k) {
            Some(v) => v,
            None => self.top.entry(k.to_owned()).or_default(),
        };
        if v.len() < MAX_TOP || value > v.last().map_or(i64::MIN, |x| x.0) {
            v.push((value, s()));
            v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            v.truncate(MAX_TOP);
        }
    }

    fn merge(&mut self, o: Agg) {
        for (k, v) in o.counts {
            *self.counts.entry(k).or_default() += v;
        }
        for (k, h) in o.hists {
            let mine = self.hists.entry(k).or_default();
            for (x, n) in h {
                *mine.entry(x).or_default() += n;
            }
        }
        for (k, v) in o.examples {
            let mine = self.examples.entry(k).or_default();
            for s in v {
                if mine.len() < MAX_EXAMPLES {
                    mine.push(s);
                }
            }
        }
        for (k, v) in o.top {
            let mine = self.top.entry(k).or_default();
            mine.extend(v);
            mine.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            mine.truncate(MAX_TOP);
        }
    }

    fn get(&self, k: &str) -> u64 {
        self.counts.get(k).copied().unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------------------------
// Loading

pub struct Tree {
    pub group: u32,
    pub instance: u16,
    pub bhav: Bhav,
    pub origin: String,
    pub downloads: bool,
}

impl Tree {
    fn label(&self) -> String {
        format!(
            "{} [{:08X}:{:04X}] {}",
            self.bhav.name(),
            self.group,
            self.instance,
            self.origin
        )
    }
}

fn content_hash(bytes: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

struct PackageContents {
    bhavs: Vec<(u32, u16, Vec<u8>)>,
    globs: Vec<(u32, u32)>,
}

/// The group the game moves a package's local-group (`0xFFFFFFFF`) resources to: one per
/// lower-cased file stem (`docs/research/r3-resource-loading.md`). The real IDs are assigned
/// per session; a CRC of the stem stands in for them.
fn local_group(path: &Path) -> u32 {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let stem = name.strip_suffix(".package").unwrap_or(&name);
    if name == "objects.package" || stem.ends_with(".bundle") {
        return 0xFFFF_FFFF;
    }
    0x6F00_0000 | (plumb_core::hash::crc24(stem.as_bytes()) & 0x00FF_FFFF)
}

fn read_package(path: &Path) -> PackageContents {
    let mut out = PackageContents {
        bhavs: Vec::new(),
        globs: Vec::new(),
    };
    let Ok(package) = Package::open(path) else {
        return out;
    };
    let local = local_group(path);
    let regroup = |g: u32| if g == 0xFFFF_FFFF { local } else { g };
    let mut seen = HashSet::new();
    for entry in package.entries_of_type(TypeId::BHAV) {
        let (g, i) = (regroup(entry.key.group), entry.key.instance);
        // The first index entry of a key wins within one package.
        if !seen.insert((g, i)) {
            continue;
        }
        if let Ok(data) = package.read(entry) {
            out.bhavs.push((g, i as u16, data.into_owned()));
        }
    }
    let mut glob_groups = HashSet::new();
    for entry in package.entries_of_type(TypeId::GLOB) {
        let g = regroup(entry.key.group);
        if !glob_groups.insert(g) {
            continue;
        }
        if let Ok(data) = package.read(entry)
            && let Ok(glob) = Glob::parse(&data)
            && let Some(semi) = glob.semiglobal_group()
        {
            out.globs.push((g, semi));
        }
    }
    out
}

/// Folders the game reads only from the newest pack.
const NEWEST_ONLY: &[&str] = &[
    "res/objects/",
    "res/objectscripts/",
    "res/overrides/",
    "res/text/",
    "res/wants/",
    "res/materials/",
    "res/globallots/",
    "res/config/",
];

const SAVE_DATA: &[&str] = &[
    "neighborhoodtemplate/",
    "userdata/",
    "/characters/",
    "/lots/",
    "/lotcatalog/",
];

pub struct Corpus {
    pub trees: Vec<Tree>,
    install_ns: HashMap<(u32, u16), usize>,
    dl_ns: HashMap<(u32, u16), usize>,
    install_glob: HashMap<u32, u32>,
    dl_glob: HashMap<u32, u32>,
    install_semi: HashSet<u32>,
    dl_semi: HashSet<u32>,
    pub load: Agg,
}

struct Ns<'a> {
    map: &'a HashMap<(u32, u16), usize>,
    glob: &'a HashMap<u32, u32>,
    semi: &'a HashSet<u32>,
}

fn load(config: &Config) -> Corpus {
    let mut load = Agg::default();
    let packs = install::find_uc_packs(&config.game_dir);
    let newest = packs
        .iter()
        .rposition(|p| p.data_dir.join("Res/Objects").is_dir())
        .unwrap_or(packs.len().saturating_sub(1));
    let mut install_map: HashMap<(u32, u16), (Vec<u8>, String)> = HashMap::new();
    let mut install_glob: HashMap<u32, u32> = HashMap::new();
    let mut all_hashes = HashSet::new();
    for (pi, pack) in packs.iter().enumerate() {
        let files = install::find_packages(&pack.data_dir);
        let contents: Vec<_> = files.par_iter().map(|f| read_package(f)).collect();
        for (path, c) in files.iter().zip(contents) {
            let rel = path
                .strip_prefix(&pack.data_dir)
                .unwrap_or(path)
                .display()
                .to_string()
                .replace('\\', "/");
            let lower = rel.to_ascii_lowercase();
            let dead = pi != newest && NEWEST_ONLY.iter().any(|p| lower.starts_with(p));
            // Neighbourhood saves and templates: per-Sim and per-lot local copies, loaded with
            // a neighbourhood, not part of the shared code base.
            let save = SAVE_DATA.iter().any(|p| lower.contains(p));
            load.c("install stored BHAVs", c.bhavs.len() as u64);
            if dead {
                load.c("install stored BHAVs in unread folders", c.bhavs.len() as u64);
            }
            if save && !dead {
                load.c(
                    "install stored BHAVs in neighbourhood data (skipped)",
                    c.bhavs.len() as u64,
                );
            }
            let dead = dead || save;
            if !c.bhavs.is_empty() && !dead {
                let folder: Vec<&str> = rel.split('/').take(2).collect();
                load.c(
                    &format!("install BHAVs read from/{} {}", pack.pack.code, folder.join("/")),
                    c.bhavs.len() as u64,
                );
            }
            for (g, i, data) in c.bhavs {
                all_hashes.insert(content_hash(&data));
                if !dead {
                    install_map.insert((g, i), (data, format!("{} {rel}", pack.pack.code)));
                }
            }
            if !dead {
                for (g, s) in c.globs {
                    install_glob.insert(g, s);
                }
            }
        }
    }
    load.c(
        "install content-unique BHAVs (all packs, all folders)",
        all_hashes.len() as u64,
    );

    let mut dl_map: HashMap<(u32, u16), (Vec<u8>, String)> = HashMap::new();
    let mut dl_glob_only: HashMap<u32, u32> = HashMap::new();
    if let Some(downloads) = config.downloads_dir().filter(|d| d.is_dir()) {
        let files = install::find_packages(&downloads);
        load.c("downloads packages", files.len() as u64);
        let contents: Vec<_> = files.par_iter().map(|f| read_package(f)).collect();
        for (path, c) in files.iter().zip(contents) {
            let rel = path
                .strip_prefix(&downloads)
                .unwrap_or(path)
                .display()
                .to_string()
                .replace('\\', "/");
            load.c("downloads stored BHAVs", c.bhavs.len() as u64);
            if !c.bhavs.is_empty() {
                load.inc("downloads packages with BHAVs");
            }
            for (g, i, data) in c.bhavs {
                dl_map.insert((g, i), (data, format!("DL {rel}")));
            }
            for (g, s) in c.globs {
                dl_glob_only.insert(g, s);
            }
        }
    }

    let mut trees = Vec::new();
    let mut install_ns = HashMap::new();
    let mut install_hashes = HashSet::new();
    let mut keys: Vec<_> = install_map.keys().copied().collect();
    keys.sort_unstable();
    for key in keys {
        let (data, origin) = install_map.remove(&key).unwrap();
        match Bhav::parse(&data) {
            Ok(bhav) => {
                let hash = content_hash(&data);
                install_hashes.insert(hash);
                install_ns.insert(key, trees.len());
                trees.push(Tree {
                    group: key.0,
                    instance: key.1,
                    bhav,
                    origin,
                    downloads: false,
                });
            }
            Err(_) => load.inc("install parse errors"),
        }
    }
    load.c("install unique trees (group, instance)", trees.len() as u64);
    load.c("install content-unique among read trees", install_hashes.len() as u64);

    let mut dl_ns = install_ns.clone();
    let mut keys: Vec<_> = dl_map.keys().copied().collect();
    keys.sort_unstable();
    let mut dl_count = 0;
    let mut dl_hashes = HashSet::new();
    for key in keys {
        let (data, origin) = dl_map.remove(&key).unwrap();
        match Bhav::parse(&data) {
            Ok(bhav) => {
                let hash = content_hash(&data);
                dl_hashes.insert(hash);
                if install_ns.contains_key(&key) {
                    load.inc("downloads trees overriding an install key");
                }
                if install_hashes.contains(&hash) {
                    load.inc("downloads trees byte-identical to an install tree");
                }
                dl_ns.insert(key, trees.len());
                trees.push(Tree {
                    group: key.0,
                    instance: key.1,
                    bhav,
                    origin,
                    downloads: true,
                });
                dl_count += 1;
            }
            Err(_) => load.inc("downloads parse errors"),
        }
    }
    load.c("downloads unique trees (group, instance)", dl_count);
    load.c("downloads content-unique trees", dl_hashes.len() as u64);

    let mut dl_glob = install_glob.clone();
    dl_glob.extend(dl_glob_only);
    let install_semi = install_glob.values().copied().collect();
    let dl_semi = dl_glob.values().copied().collect();
    Corpus {
        trees,
        install_ns,
        dl_ns,
        install_glob,
        dl_glob,
        install_semi,
        dl_semi,
        load,
    }
}

impl Corpus {
    fn ns(&self, downloads: bool) -> Ns<'_> {
        if downloads {
            Ns {
                map: &self.dl_ns,
                glob: &self.dl_glob,
                semi: &self.dl_semi,
            }
        } else {
            Ns {
                map: &self.install_ns,
                glob: &self.install_glob,
                semi: &self.install_semi,
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Res {
    Found(usize),
    /// The key doesn't exist (error 17 at run time, or the tree comes from elsewhere).
    Missing,
    /// Private or semi-global call from a tree whose group doesn't fix the running object.
    Context,
    OutOfRange,
}

fn resolve(ns: &Ns, caller_group: u32, opcode: u16) -> Res {
    let key = match opcode {
        0x0100..=0x0FFF => (GLOBAL_GROUP, opcode),
        0x1000..=0x1FFF => {
            if caller_group == GLOBAL_GROUP || (!ns.glob.contains_key(&caller_group) && ns.semi.contains(&caller_group))
            {
                return Res::Context;
            }
            (caller_group, opcode)
        }
        0x2000..=0x2710 => {
            if let Some(&semi) = ns.glob.get(&caller_group) {
                (semi, opcode)
            } else if ns.semi.contains(&caller_group) {
                (caller_group, opcode)
            } else if caller_group == GLOBAL_GROUP {
                return Res::Context;
            } else {
                return Res::Missing;
            }
        }
        _ => return Res::OutOfRange,
    };
    match ns.map.get(&key) {
        Some(&id) => Res::Found(id),
        None => Res::Missing,
    }
}

// ---------------------------------------------------------------------------------------------
// Per-node classification, from simantics-ir's primitive semantics table

const CMP_OPS: &[u8] = &[0x00, 0x01, 0x02, 0x08, 0x0E, 0x0F, 0x10];
const CMP_MODIFY_OPS: &[u8] = &[0x0B, 0x11];
const ASSIGN_OPS: &[u8] = &[
    0x03, 0x04, 0x05, 0x06, 0x07, 0x09, 0x0A, 0x0C, 0x0D, 0x12, 0x13, 0x14, 0x15,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cat {
    NeverFalse,
    CanFalse,
    Compare,
    CompareModify,
    Assign,
    ExprOther,
    Call,
    Obsolete,
}

impl Cat {
    fn name(self) -> &'static str {
        match self {
            Cat::NeverFalse => "prim never-false",
            Cat::CanFalse => "prim can-false",
            Cat::Compare => "expr compare",
            Cat::CompareModify => "expr ++</-->",
            Cat::Assign => "expr assign",
            Cat::ExprOther => "expr unknown op",
            Cat::Call => "call",
            Cat::Obsolete => "obsolete prim",
        }
    }

    fn false_dead(self) -> bool {
        matches!(self, Cat::NeverFalse | Cat::Assign)
    }
}

/// Engine kinds: prim opcodes, and Generic Sims Call ids at 128 + id.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Bits([u64; 6]);

impl Bits {
    fn set(&mut self, i: usize) {
        self.0[i / 64] |= 1 << (i % 64);
    }
    fn or(&mut self, o: &Bits) -> bool {
        let mut changed = false;
        for k in 0..6 {
            let n = self.0[k] | o.0[k];
            changed |= n != self.0[k];
            self.0[k] = n;
        }
        changed
    }
    fn count(&self) -> u32 {
        self.0.iter().map(|w| w.count_ones()).sum()
    }
    fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        (0..384).filter(|&i| self.0[i / 64] & (1 << (i % 64)) != 0)
    }
}

fn kind_name(i: usize) -> String {
    if i < 128 {
        format!("0x{i:02X}")
    } else {
        format!("0x01/{:#04X}", i - 128)
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Eff {
    use_: u128,
    /// Definitely written (kills liveness).
    def: u128,
    /// Possibly written.
    maydef: u128,
}

/// Accumulates one node's effects and tree-level temp facts.
#[derive(Default)]
struct Acc {
    e: Eff,
    max_temp: i64,
    big_temp: bool,
    indirect_read: bool,
    indirect_write: bool,
    temp_refs: Vec<u16>,
}

impl Acc {
    fn temp(&mut self, i: u16) -> u128 {
        self.temp_refs.push(i);
        self.max_temp = self.max_temp.max(i as i64);
        if i < 127 {
            1u128 << i
        } else {
            self.big_temp = true;
            0
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Yield {
    No,
    Yes,
    Dynamic,
}

struct NodeFacts {
    cat: Cat,
    acc: Acc,
    yields: Yield,
    engine: Option<usize>,
    data: bool,
    dynamic: bool,
    /// Lua, or a Generic Sims Call the table doesn't describe: may touch every temp.
    opaque: bool,
    expr: Option<Expr>,
    call: Option<(CallMode, Res)>,
    anomaly: Option<&'static str>,
}

fn node_facts(node: &ir::Node, e: &Effects, res: Option<Res>) -> NodeFacts {
    let mut f = NodeFacts {
        cat: Cat::CanFalse,
        acc: Acc {
            max_temp: -1,
            ..Default::default()
        },
        yields: Yield::No,
        engine: None,
        data: e.world == World::Data,
        dynamic: matches!(
            e.push,
            Push::Function | Push::Named | Push::NamedSync | Push::FoundAction | Push::Script
        ),
        opaque: e.reads(Slot::AnyLocal),
        expr: None,
        call: None,
        anomaly: None,
    };
    f.cat = match &node.op {
        Op::Call { args, .. } => {
            f.call = Some((args.mode(), res.unwrap_or(Res::OutOfRange)));
            Cat::Call
        }
        Op::Expr(x) => {
            f.expr = Some(*x);
            if CMP_OPS.contains(&x.op) {
                Cat::Compare
            } else if CMP_MODIFY_OPS.contains(&x.op) {
                Cat::CompareModify
            } else if ASSIGN_OPS.contains(&x.op) {
                Cat::Assign
            } else {
                Cat::ExprOther
            }
        }
        _ if e.error == Some(5) => Cat::Obsolete,
        _ if e.false_exit == FalseExit::Never => Cat::NeverFalse,
        _ => Cat::CanFalse,
    };
    // `temp[temp[i]]`; calls' and dynamic pushes' temps are the callee's business.
    let direct = !f.opaque && e.push == Push::None;
    let a = &mut f.acc;
    for &s in &e.reads {
        match s {
            Slot::Temp(i) => a.e.use_ |= a.temp(i),
            Slot::StackObject => a.e.use_ |= STACK,
            Slot::AnyTemp if f.opaque => a.e.use_ |= 0xFF,
            Slot::AnyTemp if direct => a.indirect_read = true,
            _ => {}
        }
    }
    for &(s, w) in &e.writes {
        let must = w != Write::May;
        let bits = match s {
            Slot::Temp(i) => a.temp(i),
            Slot::StackObject => STACK,
            Slot::AnyTemp if f.opaque => 0xFF,
            Slot::AnyTemp => {
                a.indirect_write |= direct;
                0
            }
            _ => 0,
        };
        a.e.maydef |= bits;
        if must {
            a.e.def |= bits;
        }
    }
    f.engine = match e.world {
        World::Engine(Engine::Generic(id)) => Some(128 + id as usize),
        World::Engine(_) => Some(node.opcode as usize),
        _ => None,
    };
    f.yields = if e.yields {
        Yield::Yes
    } else if matches!(e.push, Push::Function | Push::Named | Push::FoundAction) {
        Yield::Dynamic
    } else {
        Yield::No
    };
    if let Op::Prim(p) = &node.op
        && p.opcode == 0x2D
        && matches!(p.value("slot_in_temp"), Some(Value::Flag(true)))
        && matches!(p.value("slot"), Some(Value::Num(8..)))
    {
        f.anomaly = Some("0x2D slot_in_temp with slot >= 8");
    }
    f
}

// ---------------------------------------------------------------------------------------------
// Per-tree analysis

struct CallSite {
    node: u32,
    callee: Option<usize>,
    mode: CallMode,
}

/// Facts a later, interprocedural pass needs.
struct Local {
    n: usize,
    tree: Option<ir::Tree>,
    fx: Vec<Effects>,
    live_edges: Vec<(Succ, Option<Succ>)>,
    live_succ: Vec<Vec<Succ>>,
    live_preds: Vec<Vec<u32>>,
    reach: Vec<bool>,
    eff: Vec<Eff>,
    /// Node index → index into `calls`.
    call_at: Vec<u32>,
    calls: Vec<CallSite>,
    yields: bool,
    dyn_yield: bool,
    engine: Bits,
    data: bool,
    dynamic: bool,
    unresolved: bool,
    opaque: bool,
    maywrite: u128,
    stack_out_direct: bool,
    stack_out_path: bool,
    stack_restore_only: bool,
    can_false: bool,
    can_true: bool,
}

impl Local {
    fn empty() -> Self {
        Self {
            n: 0,
            tree: None,
            fx: Vec::new(),
            live_edges: Vec::new(),
            live_succ: Vec::new(),
            live_preds: Vec::new(),
            reach: Vec::new(),
            eff: Vec::new(),
            call_at: Vec::new(),
            calls: Vec::new(),
            yields: false,
            dyn_yield: false,
            engine: Bits::default(),
            data: false,
            dynamic: false,
            unresolved: false,
            opaque: false,
            maywrite: 0,
            stack_out_direct: false,
            stack_out_path: false,
            stack_restore_only: false,
            can_false: false,
            can_true: false,
        }
    }
}

fn tgt(bhav: &Bhav, raw: u16) -> Succ {
    Succ::from(bhav.target(raw))
}

fn reach_from0(succ: &[Vec<Succ>]) -> Vec<bool> {
    let mut seen = vec![false; succ.len()];
    if succ.is_empty() {
        return seen;
    }
    let mut work = vec![0u32];
    seen[0] = true;
    while let Some(x) = work.pop() {
        for t in &succ[x as usize] {
            if let Succ::Node(y) = *t
                && !seen[y as usize]
            {
                seen[y as usize] = true;
                work.push(y);
            }
        }
    }
    seen
}

fn distinct(t: Succ, f: Option<Succ>) -> Vec<Succ> {
    match f {
        Some(f) if f != t => vec![t, f],
        _ => vec![t],
    }
}

fn mask_str(m: u128) -> String {
    let items: Vec<String> = (0..127)
        .filter(|i| m & (1u128 << i) != 0)
        .map(|i| i.to_string())
        .collect();
    format!("{{{}}}", items.join(","))
}

fn local_analysis(t: &Tree, trees: &[Tree], ns: &Ns, a: &mut Agg) -> Local {
    let b = &t.bhav;
    let n = b.nodes.len();
    a.inc("trees");
    a.h("node count", n as i64);
    a.top("largest trees (nodes)", n as i64, || t.label());
    a.h("arg count", b.arg_count as i64);
    a.h("local count", b.local_count as i64);
    if b.arg_count > 4 {
        a.inc("trees with >4 params");
    }
    if b.arg_count > 8 {
        a.inc("trees with >8 params");
        a.ex("trees with >8 params", || {
            format!("{} ({} params)", t.label(), b.arg_count)
        });
    }
    if b.tree_type == 4 {
        a.inc("switch-type trees (type 4)");
    }
    if n == 0 {
        a.inc("zero-node trees");
        return Local::empty();
    }
    a.c("nodes", n as u64);

    // Raw and live edges.
    let raw: Vec<(Succ, Succ)> = b
        .nodes
        .iter()
        .map(|nd| (tgt(b, nd.true_target), tgt(b, nd.false_target)))
        .collect();
    let tree = ir::Tree::from_bhav(b);
    let (fx, facts): (Vec<Effects>, Vec<NodeFacts>) = tree
        .nodes
        .iter()
        .map(|nd| {
            let res = (nd.opcode >= 0x100).then(|| resolve(ns, t.group, nd.opcode));
            let argc = match res {
                Some(Res::Found(id)) => Some(trees[id].bhav.arg_count),
                _ => None,
            };
            let e = simantics_ir::effects(nd, argc);
            let f = node_facts(nd, &e, res);
            (e, f)
        })
        .unzip();
    let struct_succ: Vec<Vec<Succ>> = raw.iter().map(|&(t, f)| distinct(t, Some(f))).collect();
    let live_edges: Vec<(Succ, Option<Succ>)> = raw
        .iter()
        .zip(&facts)
        .map(|(&(t, f), nf)| (t, if nf.cat.false_dead() && f != t { None } else { Some(f) }))
        .collect();
    let live_succ: Vec<Vec<Succ>> = live_edges.iter().map(|&(t, f)| distinct(t, f)).collect();
    let sreach = reach_from0(&struct_succ);
    let reach = reach_from0(&live_succ);
    let sr = sreach.iter().filter(|&&r| r).count();
    let lr = reach.iter().filter(|&&r| r).count();
    a.c("reachable nodes (structural)", sr as u64);
    a.c("reachable nodes (live edges)", lr as u64);
    if sr < n {
        a.inc("trees with unreachable nodes (structural)");
        a.h("unreachable nodes per tree (structural, when >0)", (n - sr) as i64);
        a.top("most unreachable nodes (structural)", (n - sr) as i64, || t.label());
    }
    if lr < n {
        a.inc("trees with unreachable nodes (live edges)");
    }
    if lr < sr {
        a.inc("trees with nodes reachable only through dead false edges");
        a.c("nodes reachable only through dead false edges", (sr - lr) as u64);
        a.ex("nodes reachable only through dead false edges", || t.label());
    }

    // Item 2: exits, over structurally reachable nodes.
    let mut can_false = false;
    let mut can_true = false;
    for i in 0..n {
        if !sreach[i] {
            continue;
        }
        let cat = facts[i].cat;
        let (tt, ft) = raw[i];
        let cn = cat.name();
        a.inc(&format!("exits/{cn}/nodes"));
        let fk = match ft {
            Succ::Exit(Exit::True) => "True",
            Succ::Exit(Exit::False) => "False",
            Succ::Exit(Exit::Error) => "Error",
            Succ::Exit(_) => "invalid",
            Succ::Node(_) => "node",
        };
        a.inc(&format!("exits/{cn}/false->{fk}"));
        if tt == ft {
            a.inc(&format!("exits/{cn}/true==false"));
            a.inc("nodes with true==false");
        }
        if facts[i].opaque {
            a.inc("reachable opaque nodes (Lua, undescribed 0x01)");
        }
    }
    for i in 0..n {
        if !reach[i] {
            continue;
        }
        let (tt, ft) = live_edges[i];
        for x in std::iter::once(tt).chain(ft) {
            match x {
                Succ::Exit(Exit::True) => can_true = true,
                Succ::Exit(Exit::False) => can_false = true,
                _ => {}
            }
        }
    }
    let kind = match (can_true, can_false) {
        (true, true) => "true and false",
        (true, false) => "only true",
        (false, true) => "only false",
        (false, false) => "neither (error/loop only)",
    };
    a.inc(&format!("returns/{kind}"));
    if !can_true && !can_false {
        a.ex("returns neither true nor false", || t.label());
    }

    // Item 1: CFG over live edges.
    let g = Graph {
        succ: live_succ.clone(),
    };
    let dom = dominators(&g, 0);
    let li = loops(&g, &dom);
    let mut live_preds = vec![Vec::new(); n];
    for &x in &dom.order {
        for t2 in &live_succ[x as usize] {
            if let Succ::Node(y) = *t2 {
                live_preds[y as usize].push(x);
            }
        }
    }
    let joins = live_preds.iter().filter(|p| p.len() > 1).count();
    a.c("join points", joins as u64);
    a.h("join points per tree", joins as i64);
    if li.irreducible {
        a.inc("irreducible trees");
        a.ex("irreducible trees", || t.label());
    }
    a.h("loops per tree", li.loops.len() as i64);
    if !li.loops.is_empty() {
        a.inc("trees with loops");
        let depth = li.loops.iter().map(|l| l.depth).max().unwrap_or(0);
        a.h("max loop nesting (trees with loops)", depth as i64);
        a.top("deepest loop nesting", depth as i64, || t.label());
        if li.loops.iter().any(|l| l.header == 0) {
            a.inc("trees whose node 0 is a loop header");
            a.ex("trees whose node 0 is a loop header", || t.label());
        }
        for l in &li.loops {
            a.inc("loops");
            a.h("loop body size", l.body.len() as i64);
            a.h("loop exits to nodes (distinct targets)", l.node_exits as i64);
            a.h("loop exits incl. returns (distinct targets)", l.all_exits as i64);
            if l.node_exits >= 2 {
                a.inc("loops with >=2 distinct in-tree exit targets");
                a.ex("loops with >=2 distinct in-tree exit targets", || {
                    format!("{} header {}", t.label(), l.header)
                });
            }
            if l.all_exits >= 2 {
                a.inc("loops with >=2 distinct exit targets incl. returns");
            }
            if l.all_exits == 0 {
                a.inc("loops with no exit (infinite unless error)");
                let op = b.nodes[l.header as usize].opcode;
                a.inc(&format!("loops with no exit/header opcode {op:#06X}"));
                a.ex("loops with no exit", || {
                    format!("{} header {} size {}", t.label(), l.header, l.body.len())
                });
            }
            if l.body.len() == 1 {
                let op = b.nodes[l.header as usize].opcode;
                a.inc(&format!("self-loops/opcode {op:#06X}"));
            }
        }
    }

    // Structuring.
    if n <= MAX_STRUCTURE_NODES && !li.irreducible {
        let plain = cfg::structure(&g, 0).expect("reducible");
        let (collapsed, merged) = cfg::collapse_short_circuit(&g, &dom, 0);
        let sc = cfg::structure(&collapsed, 0).expect("collapsing keeps reducibility");
        let (dup, copies) = cfg::duplicate_tails(&collapsed, 0, 3);
        let scd = cfg::structure(&dup, 0).expect("tail duplication keeps reducibility");
        a.c("short-circuit nodes merged by the structurer", merged as u64);
        a.c("tail-dup node copies added", copies as u64);
        for p in cfg::PLACEMENTS {
            let j = cfg::structure_with(&dup, 0, p).expect("reducible");
            a.c(
                &format!("structured by placement (sc+dup)/{p:?}/gotos"),
                j.gotos() as u64,
            );
            if j.gotos() > 0 {
                a.inc(&format!("structured by placement (sc+dup)/{p:?}/trees needing goto"));
            }
        }
        for (label, j) in [
            ("plain", plain),
            ("short-circuit", sc),
            ("short-circuit + tail-dup", scd),
        ] {
            a.inc(&format!("structured/{label}/trees"));
            a.h(&format!("structured/{label}/gotos per tree"), j.gotos() as i64);
            if j.gotos() > 0 {
                a.inc(&format!("structured/{label}/trees needing goto"));
                a.top(&format!("structured/{label}/most gotos"), j.gotos() as i64, || {
                    t.label()
                });
            }
            a.c(&format!("structured/{label}/forward gotos"), j.forward_goto as u64);
            a.c(&format!("structured/{label}/multi-level breaks"), j.multi_break as u64);
            a.c(
                &format!("structured/{label}/multi-level continues"),
                j.multi_continue as u64,
            );
            a.c(&format!("structured/{label}/innermost breaks"), j.breaks as u64);
            a.c(&format!("structured/{label}/innermost continues"), j.continues as u64);
            a.c(&format!("structured/{label}/labeled blocks emitted"), j.blocks as u64);
            if j.multi_break + j.multi_continue > 0 {
                a.inc(&format!("structured/{label}/trees with multi-level break/continue"));
            }
            if label == "short-circuit + tail-dup" {
                if j.multi_continue > 0 {
                    a.top(
                        "smallest trees with a multi-level continue (sc+dup; value = -nodes)",
                        -(n as i64),
                        || t.label(),
                    );
                }
                if j.multi_break > 0 {
                    a.top(
                        "smallest trees with a multi-level break (sc+dup; value = -nodes)",
                        -(n as i64),
                        || t.label(),
                    );
                }
                if j.forward_goto > 0 {
                    a.top(
                        "smallest trees with a forward goto (sc+dup; value = -nodes)",
                        -(n as i64),
                        || t.label(),
                    );
                }
            }
        }
    } else if !li.irreducible {
        a.inc("trees too large to structure");
    }

    // Item 3: switch chains and short-circuit shapes over live edges.
    let link = |i: usize| -> Option<usize> {
        let e = facts[i].expr.filter(|e| e.op == 0x02)?;
        let (_, f) = live_edges[i];
        let Some(Succ::Node(j)) = f else { return None };
        let j = j as usize;
        let ej = facts[j].expr.filter(|ej| ej.op == 0x02)?;
        (ej.lhs == e.lhs && live_preds[j].len() == 1 && j != i).then_some(j)
    };
    let mut is_target = vec![false; n];
    for (i, _) in reach.iter().enumerate().filter(|(_, r)| **r) {
        if let Some(j) = link(i) {
            is_target[j] = true;
        }
    }
    for i in 0..n {
        if !reach[i] || is_target[i] || facts[i].expr.is_none_or(|e| e.op != 0x02) {
            continue;
        }
        let mut len = 1;
        let mut cur = i;
        let mut seen = HashSet::new();
        seen.insert(i);
        while let Some(j) = link(cur) {
            if !seen.insert(j) {
                break;
            }
            len += 1;
            cur = j;
        }
        if len >= 2 {
            a.inc("== chains (len>=2)");
            a.h("== chain length", len as i64);
            if len >= 3 {
                a.inc("== chains (len>=3)");
            }
            a.top("longest == chains", len as i64, || format!("{} at node {i}", t.label()));
        }
    }
    for i in 0..n {
        if !reach[i] {
            continue;
        }
        let (ta, Some(fa)) = live_edges[i] else { continue };
        if ta == fa {
            continue;
        }
        for (k, bt) in [ta, fa].into_iter().enumerate() {
            let Succ::Node(bn) = bt else { continue };
            let bn = bn as usize;
            if bn == i || bn == 0 || live_preds[bn].len() != 1 {
                continue;
            }
            let x = if k == 0 { fa } else { ta };
            let a_pol_true = k == 1; // A reaches X on true when B is on A's false edge.
            let (tb, Some(fb)) = live_edges[bn] else { continue };
            if tb == fb {
                continue;
            }
            let b_pol_true = if tb == x {
                true
            } else if fb == x {
                false
            } else {
                continue;
            };
            let shape = match (a_pol_true, b_pol_true) {
                (false, false) => "and (A false->X, B false->X)",
                (true, true) => "or (A true->X, B true->X)",
                _ => "mixed polarity",
            };
            let xk = match x {
                Succ::Node(_) => "node",
                Succ::Exit(Exit::True) => "True",
                Succ::Exit(Exit::False) => "False",
                Succ::Exit(Exit::Error) => "Error",
                Succ::Exit(_) => "invalid",
            };
            a.inc(&format!("short-circuit/{shape}/X={xk}"));
        }
    }

    // Item 4/5: effects and tree-level temp facts.
    let mut eff = Vec::with_capacity(n);
    let mut max_temp = -1i64;
    let mut big_temp = false;
    let mut indirect = false;
    let mut call_at = vec![u32::MAX; n];
    let mut calls = Vec::new();
    let mut l = Local::empty();
    for (i, nf) in facts.iter().enumerate() {
        eff.push(nf.acc.e);
        if !reach[i] {
            continue;
        }
        max_temp = max_temp.max(nf.acc.max_temp);
        big_temp |= nf.acc.big_temp;
        indirect |= nf.acc.indirect_read || nf.acc.indirect_write;
        for &v in &nf.acc.temp_refs {
            a.h("temp index referenced", v.min(64) as i64);
        }
        if nf.acc.indirect_write {
            a.inc("nodes writing temp[temp[i]]");
        }
        if let Some(an) = nf.anomaly {
            a.inc(&format!("anomaly/{an}"));
        }
        if nf.acc.big_temp {
            a.ex("nodes with a temp index >= 127", || {
                let nd = &b.nodes[i];
                let ops: Vec<String> = nd.operands.iter().map(|x| format!("{x:02X}")).collect();
                format!(
                    "{} node {i} op {:#06X} v{} {}",
                    t.label(),
                    nd.opcode,
                    nd.node_version,
                    ops.join(" ")
                )
            });
        }
        l.maywrite |= nf.acc.e.maydef;
        l.opaque |= nf.opaque;
        match nf.yields {
            Yield::Yes => l.yields = true,
            Yield::Dynamic => l.dyn_yield = true,
            Yield::No => {}
        }
        if let Some(k) = nf.engine {
            l.engine.set(k);
        }
        l.data |= nf.data;
        l.dynamic |= nf.dynamic;
        if let Some((mode, res)) = nf.call {
            a.inc(&format!("call modes/{mode}"));
            let r = match res {
                Res::Found(_) => "resolved",
                Res::Missing => "missing",
                Res::Context => "context-dependent (private/semi from global or semi-global)",
                Res::OutOfRange => "out of range",
            };
            a.inc(&format!("call resolution/{r}"));
            let scope = match b.nodes[i].opcode {
                0x0100..=0x0FFF => "global",
                0x1000..=0x1FFF => "private",
                0x2000..=0x2710 => "semi-global",
                _ => "out of range",
            };
            let caller = if t.group == GLOBAL_GROUP {
                "global tree"
            } else if ns.glob.contains_key(&t.group) {
                "object group (has GLOB)"
            } else if ns.semi.contains(&t.group) {
                "semi-global library"
            } else {
                "group without GLOB"
            };
            a.inc(&format!("calls by scope/{scope} call from {caller} ({r})"));
            let callee = match res {
                Res::Found(id) => Some(id),
                _ => {
                    l.unresolved = true;
                    None
                }
            };
            if let Some(id) = callee {
                let argc = trees[id].bhav.arg_count;
                if argc > 4 {
                    a.inc(&format!("calls to >4-param callees/{mode}"));
                }
                if argc > 8 {
                    a.inc(&format!("calls to >8-param callees/{mode}"));
                }
                if mode == CallMode::Values && argc > 4 {
                    a.ex("values-mode calls to >4-param callees", || {
                        format!("{} node {i} → {}", t.label(), trees[id].label())
                    });
                }
            }
            call_at[i] = calls.len() as u32;
            calls.push(CallSite {
                node: i as u32,
                callee,
                mode,
            });
        }
    }
    a.h("max temp index per tree (-1 = none)", max_temp);
    a.top("highest temp index", max_temp, || t.label());
    if big_temp {
        a.inc("trees with temp index >= 127");
    }
    if indirect {
        a.inc("trees with temp[temp[i]]");
    }
    if l.opaque {
        a.inc("trees with reachable opaque nodes (Lua, undescribed 0x01)");
    }

    // Temps-mode calls: temps set in the straight-line run before the call.
    for c in &calls {
        if c.mode != CallMode::Temps {
            continue;
        }
        let mut cur = c.node as usize;
        let mut set: u128 = 0;
        let mut steps = 0;
        while live_preds[cur].len() == 1 && steps < 16 {
            let p = live_preds[cur][0] as usize;
            if p == c.node as usize || facts[p].call.is_some() || facts[p].opaque {
                break;
            }
            set |= eff[p].def & TEMPS;
            cur = p;
            steps += 1;
        }
        let ones = set.count_ones();
        a.h("temps-mode calls: temps written just before", ones as i64);
        a.inc(&format!("temps-mode calls: set before = {}", mask_str(set)));
        if let Some(id) = c.callee {
            let argc = (trees[id].bhav.arg_count as u32).min(8);
            let want: u128 = if argc == 0 { 0 } else { (1u128 << argc) - 1 };
            let rel = if argc == 0 {
                "callee takes no params"
            } else if set & want == want {
                "all callee params set just before"
            } else if set & want != 0 {
                "some callee params set just before"
            } else {
                "no callee param set just before"
            };
            a.inc(&format!("temps-mode calls/{rel}"));
            a.h("temps-mode calls: callee param count", argc as i64);
        }
    }

    // Stack object as output. A write `stack.id := X` where X was saved from stack.id earlier
    // (`X := stack.id`) is a restore. A non-restore write is an output when its true edge goes
    // to True (direct), or reaches True through nodes that neither use nor set the stack
    // object (tail).
    let saves: HashSet<(u8, u16)> = (0..n)
        .filter(|&i| reach[i])
        .filter_map(|i| facts[i].expr)
        .filter(|e| e.op == 0x05 && e.rhs.owner == 0x0A)
        .map(|e| (e.lhs.owner, e.lhs.value))
        .collect();
    let mut any_write = false;
    let mut all_restore = true;
    for i in 0..n {
        if !reach[i] || eff[i].def & STACK == 0 {
            continue;
        }
        any_write = true;
        let restore = facts[i]
            .expr
            .is_some_and(|e| e.op == 0x05 && e.lhs.owner == 0x0A && saves.contains(&(e.rhs.owner, e.rhs.value)));
        if restore {
            continue;
        }
        all_restore = false;
        let (tt, _) = raw[i];
        if tt == Succ::Exit(Exit::True) {
            l.stack_out_direct = true;
        }
        let mut seen = vec![false; n];
        let mut work = vec![tt];
        while let Some(x) = work.pop() {
            match x {
                Succ::Exit(Exit::True) => {
                    l.stack_out_path = true;
                    break;
                }
                Succ::Node(y) if !seen[y as usize] && (eff[y as usize].def | eff[y as usize].use_) & STACK == 0 => {
                    seen[y as usize] = true;
                    work.extend(live_succ[y as usize].iter().copied());
                }
                _ => {}
            }
        }
    }
    l.stack_restore_only = any_write && all_restore;
    if any_write && !saves.is_empty() {
        a.inc("trees saving stack.id and writing it");
    }
    if l.stack_restore_only {
        a.inc("trees whose every stack write restores a saved value");
    }
    if l.maywrite & STACK != 0 {
        a.inc("trees writing stack.id (locally)");
    }
    if l.stack_out_direct {
        a.inc("trees: stack write directly before return true");
    }
    if l.stack_out_path {
        a.inc("trees: non-restore stack write, then return true with no stack use");
    }

    // Locals used vs declared.
    let mut max_local = -1i64;
    for (i, nd) in b.nodes.iter().enumerate() {
        if !reach[i] {
            continue;
        }
        if let Some(e) = facts[i].expr {
            for r in [e.lhs, e.rhs] {
                if r.owner == 0x19 {
                    max_local = max_local.max(r.value as i64);
                }
            }
        }
        let _ = nd;
    }
    if max_local >= b.local_count as i64 {
        a.inc("trees using a local index >= local count (Expression)");
    }

    l.n = n;
    l.tree = Some(tree);
    l.fx = fx;
    l.live_edges = live_edges;
    l.live_succ = live_succ;
    l.live_preds = live_preds;
    l.reach = reach;
    l.eff = eff;
    l.call_at = call_at;
    l.calls = calls;
    l.can_false = can_false;
    l.can_true = can_true;
    l
}

/// Backward liveness over live edges; call nodes use `extra(call)` in addition.
fn mask(s: SlotSet) -> u128 {
    s.temp_mask() as u128 | if s.contains(Slot::StackObject) { STACK } else { 0 }
}

/// Live temps and stack object on entry to and after each node, with nothing live at the
/// return. A call also reads the temps `extra` gives; other pushed frames read nothing.
fn liveness(l: &Local, extra: impl Fn(&CallSite) -> u128) -> (Vec<u128>, Vec<u128>) {
    let Some(tree) = &l.tree else {
        return (Vec::new(), Vec::new());
    };
    let flow = Flow::new(tree, &l.fx, |i| {
        let reads = match l.call_at[i] {
            u32::MAX => 0,
            k => extra(&l.calls[k as usize]),
        };
        let mut slots = SlotSet::temps(reads as u8);
        if reads & STACK != 0 {
            slots |= SlotSet::stack_object();
        }
        Some(CallSummary {
            reads: slots,
            writes: SlotSet::EMPTY,
            may_write: SlotSet::EMPTY,
        })
    });
    let live = dataflow::liveness(&flow, SlotSet::EMPTY);
    let live_in = live.live_in.iter().map(|&s| mask(s)).collect();
    let live_out = (0..l.n).map(|i| mask(live.live_out(&flow, i))).collect();
    (live_in, live_out)
}

// ---------------------------------------------------------------------------------------------
// Interprocedural summaries

struct Summary {
    yields: Vec<bool>,
    dyn_yield: Vec<bool>,
    engine: Vec<Bits>,
    data: Vec<bool>,
    dynamic: Vec<bool>,
    unresolved: Vec<bool>,
    maywrite: Vec<u128>,
    entry_live: Vec<u128>,
    can_false: Vec<bool>,
}

fn summarize(locals: &[Local]) -> (Summary, usize) {
    let m = locals.len();
    let mut s = Summary {
        yields: locals.iter().map(|l| l.yields).collect(),
        dyn_yield: locals.iter().map(|l| l.dyn_yield).collect(),
        engine: locals.iter().map(|l| l.engine).collect(),
        data: locals.iter().map(|l| l.data).collect(),
        dynamic: locals.iter().map(|l| l.dynamic).collect(),
        unresolved: locals.iter().map(|l| l.unresolved).collect(),
        maywrite: locals.iter().map(|l| l.maywrite).collect(),
        entry_live: vec![0; m],
        can_false: locals.iter().map(|l| l.can_false).collect(),
    };
    // Monotone OR propagation, Gauss-Seidel.
    let mut changed = true;
    while changed {
        changed = false;
        for (t, local) in locals.iter().enumerate().take(m) {
            for c in &local.calls {
                let Some(callee) = c.callee else { continue };
                if callee == t {
                    continue;
                }
                macro_rules! or_bool {
                    ($f:ident) => {
                        if s.$f[callee] && !s.$f[t] {
                            s.$f[t] = true;
                            changed = true;
                        }
                    };
                }
                or_bool!(yields);
                or_bool!(dyn_yield);
                or_bool!(data);
                or_bool!(dynamic);
                or_bool!(unresolved);
                let e = s.engine[callee];
                changed |= s.engine[t].or(&e);
                let w = s.maywrite[t] | s.maywrite[callee];
                if w != s.maywrite[t] {
                    s.maywrite[t] = w;
                    changed = true;
                }
            }
        }
    }
    // Entry liveness, Jacobi iterations in parallel.
    let mut rounds = 0;
    loop {
        rounds += 1;
        let next: Vec<u128> = locals
            .par_iter()
            .map(|l| {
                if l.n == 0 {
                    return 0;
                }
                let (live_in, _) = liveness(l, |c| c.callee.map_or(0, |id| s.entry_live[id]));
                live_in[0]
            })
            .collect();
        let done = next == s.entry_live;
        s.entry_live = next;
        if done || rounds > 200 {
            break;
        }
    }
    (s, rounds)
}

fn final_pass(t: &Tree, trees: &[Tree], l: &Local, s: &Summary, id: usize, a: &mut Agg, locals: &[Local]) {
    if l.n == 0 {
        return;
    }
    // Item 7: yields.
    let y = if s.yields[id] {
        "may yield"
    } else if s.dyn_yield[id] || s.unresolved[id] {
        "no known yield, but reaches a dynamic or unresolved call"
    } else {
        "never yields"
    };
    a.inc(&format!("yield/{y}"));
    if l.yields {
        a.inc("yield/directly contains a yielding primitive");
    }

    // Item 8: testability.
    let k = s.engine[id].count();
    let bucket = match k {
        0 => "0",
        1..=2 => "1-2",
        3..=5 => "3-5",
        6..=10 => "6-10",
        _ => ">10",
    };
    a.inc(&format!("engine kinds reachable/{bucket}"));
    a.h("engine kinds reachable per tree", k as i64);
    for kk in s.engine[id].iter() {
        a.inc(&format!("engine kind in closure/{}", kind_name(kk)));
        if k == 1 {
            a.inc(&format!("engine kind of single-kind trees/{}", kind_name(kk)));
        }
    }
    for kk in l.engine.iter() {
        a.inc(&format!("engine kind used directly/{}", kind_name(kk)));
    }
    let unknown = s.dynamic[id] || s.unresolved[id];
    let class = match (k, s.data[id], unknown) {
        (0, false, false) => "pure only",
        (0, true, false) => "pure + data only",
        (0, _, true) => "no known engine prim, but dynamic/unresolved calls",
        (_, _, false) => "engine, fully resolved",
        (_, _, true) => "engine, plus dynamic/unresolved calls",
    };
    a.inc(&format!("testability/{class}"));
    if class == "pure only" && l.n >= 20 {
        a.top("largest pure-only trees", l.n as i64, || t.label());
    }

    // Item 4/5 with summaries.
    let (live_in, live_out) = liveness(l, |c| c.callee.map_or(0, |cid| s.entry_live[cid]));
    let (local_in, _) = liveness(l, |_| 0);
    let inputs = live_in[0] & TEMPS;
    let local_inputs = local_in[0] & TEMPS;
    a.h(
        "temps read before written from entry (interprocedural)",
        inputs.count_ones() as i64,
    );
    a.h(
        "temps read before written from entry (own nodes only)",
        local_inputs.count_ones() as i64,
    );
    for i in 0..127 {
        if inputs & (1u128 << i) != 0 {
            a.h("input temp indices (interprocedural)", i as i64);
        }
    }
    if inputs != 0 {
        a.inc("trees taking inputs via temps (interprocedural)");
    }
    if local_inputs != 0 {
        a.inc("trees taking inputs via temps (own nodes)");
    }
    if live_in[0] & STACK != 0 {
        a.inc("trees reading the stack object before setting it (interprocedural)");
    }
    for c in &l.calls {
        let out = live_out[c.node as usize];
        let after = out & TEMPS;
        a.h("calls: temps read after call before rewrite", after.count_ones() as i64);
        if let Some(cid) = c.callee {
            let results = after & s.maywrite[cid] & TEMPS;
            a.h(
                "calls: result temps (read after, callee may write)",
                results.count_ones() as i64,
            );
            for i in 0..127 {
                if results & (1u128 << i) != 0 {
                    a.h("result temp indices", i as i64);
                }
            }
            let callee = &locals[cid];
            let kind = if s.maywrite[cid] & STACK == 0 {
                "callee never writes stack.id (transitively)"
            } else if callee.stack_out_direct {
                "callee: non-restore stack write directly before return true"
            } else if callee.stack_out_path {
                "callee: non-restore stack write, then return true with no stack use"
            } else if callee.stack_restore_only {
                "callee: own stack writes all restore a saved value"
            } else if callee.maywrite & STACK == 0 {
                "callee: only its callees write stack.id"
            } else {
                "callee writes stack.id otherwise"
            };
            if out & STACK != 0 {
                a.inc(&format!("stack read after call/{kind}"));
                if kind.contains("directly before") {
                    a.ex("stack read after call, callee sets stack then returns true", || {
                        format!("{} node {} → {}", t.label(), c.node, trees[cid].label())
                    });
                }
            } else {
                a.inc(&format!("stack not read after call/{kind}"));
            }
            if !s.can_false[cid] {
                a.inc("calls whose callee never returns false (own edges)");
                let fk = match l.live_edges[c.node as usize].1 {
                    Some(Succ::Exit(Exit::Error)) => "Error",
                    Some(Succ::Exit(Exit::True)) => "True",
                    Some(Succ::Exit(Exit::False)) => "False",
                    Some(Succ::Node(_)) => "node",
                    _ => "other",
                };
                a.inc(&format!("calls whose callee never returns false/caller false->{fk}"));
            } else {
                let fk = match l.live_edges[c.node as usize].1 {
                    Some(Succ::Exit(Exit::Error)) => "Error",
                    Some(Succ::Exit(Exit::True)) => "True",
                    Some(Succ::Exit(Exit::False)) => "False",
                    Some(Succ::Node(_)) => "node",
                    _ => "other",
                };
                a.inc(&format!("calls whose callee can return false/caller false->{fk}"));
            }
        } else if out & STACK != 0 {
            a.inc("stack read after call/callee unresolved");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Driver and report

pub fn run(config: &Config, out_dir: &Path) -> Result<()> {
    let started = Instant::now();
    let corpus = load(config);
    let loaded = started.elapsed().as_secs_f64();
    let trees = &corpus.trees;
    let pool = rayon::ThreadPoolBuilder::new().stack_size(64 << 20).build()?;
    let (locals, mut aggs): (Vec<Local>, Vec<(bool, Agg)>) = pool.install(|| {
        trees
            .par_iter()
            .map(|t| {
                let mut a = Agg::default();
                let l = local_analysis(t, trees, &corpus.ns(t.downloads), &mut a);
                (l, (t.downloads, a))
            })
            .unzip()
    });
    let (summary, rounds) = summarize(&locals);
    let finals: Vec<(bool, Agg)> = (0..trees.len())
        .into_par_iter()
        .map(|id| {
            let mut a = Agg::default();
            final_pass(&trees[id], trees, &locals[id], &summary, id, &mut a, &locals);
            (trees[id].downloads, a)
        })
        .collect();
    aggs.extend(finals);
    let (install, downloads) = aggs
        .into_par_iter()
        .fold(
            || (Agg::default(), Agg::default()),
            |(mut i, mut d), (dl, a)| {
                if dl {
                    d.merge(a)
                } else {
                    i.merge(a)
                }
                (i, d)
            },
        )
        .reduce(
            || (Agg::default(), Agg::default()),
            |(mut i1, mut d1), (i2, d2)| {
                i1.merge(i2);
                d1.merge(d2);
                (i1, d1)
            },
        );
    let elapsed = started.elapsed().as_secs_f64();
    std::fs::create_dir_all(out_dir)?;
    let json = serde_json::json!({
        "load": corpus.load,
        "install": install,
        "downloads": downloads,
        "liveness_rounds": rounds,
    });
    std::fs::write(out_dir.join("flow.json"), serde_json::to_string_pretty(&json)?)?;
    let md = report(&corpus.load, &install, &downloads, loaded, elapsed, rounds);
    std::fs::write(out_dir.join("flow.md"), &md)?;
    println!("{md}");
    Ok(())
}

fn pct(a: u64, b: u64) -> String {
    if b == 0 {
        "–".to_owned()
    } else {
        format!("{:.1}%", 100.0 * a as f64 / b as f64)
    }
}

fn quantiles(h: Option<&BTreeMap<i64, u64>>) -> String {
    let Some(h) = h else { return "none".to_owned() };
    let total: u64 = h.values().sum();
    if total == 0 {
        return "none".to_owned();
    }
    let q = |p: f64| {
        let target = ((total as f64) * p).ceil().max(1.0) as u64;
        let mut seen = 0;
        for (k, v) in h {
            seen += v;
            if seen >= target {
                return *k;
            }
        }
        *h.keys().last().unwrap()
    };
    let mean = h.iter().map(|(k, v)| *k as f64 * *v as f64).sum::<f64>() / total as f64;
    format!(
        "n {total}, mean {mean:.2}, median {}, p90 {}, p99 {}, max {}",
        q(0.5),
        q(0.9),
        q(0.99),
        h.keys().last().unwrap()
    )
}

fn hist_line(h: Option<&BTreeMap<i64, u64>>, cap: usize) -> String {
    let Some(h) = h else { return "none".to_owned() };
    let mut items: Vec<String> = h.iter().take(cap).map(|(k, v)| format!("{k}: {v}")).collect();
    if h.len() > cap {
        let rest: u64 = h.iter().skip(cap).map(|(_, v)| v).sum();
        items.push(format!("more: {rest}"));
    }
    items.join(", ")
}

fn bucketed(h: Option<&BTreeMap<i64, u64>>, edges: &[i64]) -> String {
    let Some(h) = h else { return "none".to_owned() };
    let mut out = Vec::new();
    let mut lo = i64::MIN;
    for &e in edges {
        let n: u64 = h.range(lo..=e).map(|(_, v)| v).sum();
        let label = if lo == i64::MIN || lo == e {
            format!("{e}")
        } else {
            format!("{lo}–{e}")
        };
        let label = if lo == i64::MIN { format!("≤{e}") } else { label };
        out.push(format!("{label}: {n}"));
        lo = e + 1;
    }
    let n: u64 = h.range(lo..).map(|(_, v)| v).sum();
    out.push(format!("≥{lo}: {n}"));
    out.join(", ")
}

fn report(load: &Agg, i: &Agg, d: &Agg, loaded: f64, elapsed: f64, rounds: usize) -> String {
    let mut md = String::new();
    let w = &mut md;
    writeln!(w, "# BHAV flow survey (generated)\n").unwrap();
    writeln!(
        w,
        "Loaded in {loaded:.1} s, total {elapsed:.1} s; entry liveness converged in {rounds} rounds.\n"
    )
    .unwrap();
    writeln!(w, "## Corpus\n").unwrap();
    for (k, v) in &load.counts {
        writeln!(w, "- {k}: {v}").unwrap();
    }
    for (title, a) in [("Install (Maxis)", i), ("Downloads", d)] {
        section(w, title, a);
    }
    md
}

fn section(w: &mut String, title: &str, a: &Agg) {
    let trees = a.get("trees");
    let nonempty = trees - a.get("zero-node trees");
    writeln!(w, "\n## {title}\n").unwrap();
    writeln!(
        w,
        "Unique trees: {trees} ({} with zero nodes), nodes {}.\n",
        a.get("zero-node trees"),
        a.get("nodes")
    )
    .unwrap();
    writeln!(w, "### Counters\n").unwrap();
    writeln!(w, "| Counter | Value | Share of non-empty trees |\n|---|---:|---:|").unwrap();
    const GROUPED: &[&str] = &[
        "engine kind in closure/",
        "engine kind used directly/",
        "engine kind of single-kind trees/",
        "temps-mode calls: set before = ",
        "self-loops/opcode ",
        "loops with no exit/header opcode ",
    ];
    for (k, v) in &a.counts {
        if GROUPED.iter().any(|g| k.starts_with(g)) {
            continue;
        }
        writeln!(w, "| {k} | {v} | {} |", pct(*v, nonempty)).unwrap();
    }
    writeln!(w, "\n### Grouped counters (most frequent first)\n").unwrap();
    for g in GROUPED {
        let mut items: Vec<_> = a
            .counts
            .iter()
            .filter_map(|(k, v)| k.strip_prefix(g).map(|s| (*v, s)))
            .collect();
        items.sort_by_key(|x| std::cmp::Reverse(x.0));
        let shown: Vec<String> = items.iter().take(25).map(|(v, s)| format!("{s}: {v}")).collect();
        writeln!(w, "- **{}**: {}", g.trim_end_matches(['/', ' ', '=']), shown.join(", ")).unwrap();
    }
    writeln!(w, "\n### Distributions\n").unwrap();
    for (k, h) in &a.hists {
        writeln!(w, "- **{k}**: {}", quantiles(Some(h))).unwrap();
        writeln!(w, "  - {}", hist_line(Some(h), 24)).unwrap();
    }
    writeln!(
        w,
        "\n- node count buckets: {}",
        bucketed(a.hists.get("node count"), &[0, 5, 10, 20, 50, 100, 200, 400])
    )
    .unwrap();
    writeln!(w, "\n### Top lists\n").unwrap();
    for (k, v) in &a.top {
        writeln!(w, "- **{k}**:").unwrap();
        for (n, s) in v.iter().take(8) {
            writeln!(w, "  - {n}: {s}").unwrap();
        }
    }
    writeln!(w, "\n### Examples\n").unwrap();
    for (k, v) in &a.examples {
        writeln!(w, "- **{k}**:").unwrap();
        for s in v {
            writeln!(w, "  - {s}").unwrap();
        }
    }
}
