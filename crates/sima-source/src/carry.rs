//! The comments a `.sasm` tree's author wrote, carried into its Sima when [`crate::convert`]
//! turns it into Sima.

use std::collections::BTreeMap;

use plumb_core::ResourceKey;
use plumb_resources::Bhav;
use plumb_source::sima::{Compiled, Declared, Sima, SimaFile};
use plumb_source::{Diagnostic, PackageSymbols, Resources};
use simantics_asm::Context;

use crate::Compiler;

/// The comments of a `.sasm` tree that its disassembly doesn't write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Written {
    /// Before its `bhav` line, as written.
    pub before: Vec<String>,
    /// Above or after each node's instruction, as lines without their `//`.
    pub nodes: BTreeMap<u16, String>,
    /// After its last node, as written.
    pub end: Vec<String>,
}

impl Written {
    pub fn is_empty(&self) -> bool {
        self.before.is_empty() && self.nodes.is_empty() && self.end.is_empty()
    }
}

/// The comments of `text`, a `.sasm` file holding the tree `key` of `resources`, that its
/// disassembly doesn't write.
pub fn written(text: &str, key: ResourceKey, resources: &dyn Resources, symbols: &PackageSymbols) -> Written {
    let names = symbols.for_tree(key.group, key.instance);
    let frame = symbols.frame(key.group, key.instance);
    let assembled = simantics_asm::assemble_allocated(text, |_| Some(key.instance), |i| symbols.for_tree(key.group, i));
    let Ok([a]) = assembled.as_deref() else {
        return Written::default();
    };
    let generated = resources
        .get(&key)
        .and_then(|d| Bhav::parse(&d).ok())
        .map(|bhav| {
            let cx = Context {
                symbols: &names,
                frame: &frame,
            };
            let d = simantics_asm::disasm::disassemble_with(key.instance, &bhav, cx, true);
            let starts = line_starts(&d.text);
            let at: Vec<usize> = d.lines.iter().map(|&l| starts[l as usize]).collect();
            trailing(&d.text, &at)
        })
        .unwrap_or_default();
    let header = text
        .lines()
        .scan(0, |at, line| {
            let start = *at;
            *at += line.len() + 1;
            Some((start, line))
        })
        .find(|(_, l)| l.trim_start().starts_with("bhav"))
        .map_or(0, |(start, _)| start);
    let mut out = Written::default();
    let mine = trailing(text, &a.nodes_at);
    for (at, c) in sima::parse::comments_at(text) {
        if let Some((node, _)) = mine.iter().find(|(_, (start, _))| *start == at) {
            if generated.get(node).map(|(_, g)| g) != Some(&c) {
                push(&mut out.nodes, *node, &c);
            }
            continue;
        }
        match a.nodes_at.iter().position(|&n| n > at) {
            _ if at < header => out.before.push(c),
            Some(i) => push(&mut out.nodes, i as u16, &c),
            None => out.end.push(c),
        }
    }
    out
}

/// The comment ending the line of each node's instruction, and where it starts.
fn trailing(text: &str, nodes_at: &[usize]) -> BTreeMap<u16, (usize, String)> {
    let mut out = BTreeMap::new();
    for (at, c) in sima::parse::comments_at(text) {
        let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
        if let Some(i) = nodes_at.iter().rposition(|&n| n >= line && n < at) {
            out.insert(i as u16, (at, c));
        }
    }
    out
}

fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

/// Adds `comment`'s lines, without their `//`, to a node's.
fn push(nodes: &mut BTreeMap<u16, String>, node: u16, comment: &str) {
    let text = comment
        .strip_prefix("//")
        .map_or(comment, |l| l.strip_prefix(' ').unwrap_or(l));
    let entry = nodes.entry(node).or_default();
    if !entry.is_empty() {
        entry.push('\n');
    }
    entry.push_str(text);
}

/// [`Compiler`], decompiling with the comments of the trees' `.sasm` files.
pub struct Carrying {
    pub written: BTreeMap<ResourceKey, Written>,
}

impl Sima for Carrying {
    fn declared(&self, path: &str, text: &str) -> Result<Vec<Declared>, Diagnostic> {
        Compiler.declared(path, text)
    }

    fn compile(&self, files: &[SimaFile], resources: &dyn Resources, symbols: &PackageSymbols) -> Vec<Compiled> {
        Compiler.compile(files, resources, symbols)
    }

    fn decompile(
        &self,
        resources: &dyn Resources,
        symbols: &PackageSymbols,
        keys: &[ResourceKey],
    ) -> Vec<Result<String, String>> {
        crate::decompile(resources, symbols, keys, &|k| self.written.get(&k))
    }

    fn equivalent(
        &self,
        resources: &dyn Resources,
        symbols: &PackageSymbols,
        key: ResourceKey,
        built: &[u8],
    ) -> Result<(), String> {
        Compiler.equivalent(resources, symbols, key, built)
    }
}

/// Where each of `comments` on `bhav`'s nodes goes in the printout of `function`, its Sima: on
/// its node where a statement shows that node, or else on the first node that one does along
/// its true, then false successors, or for a node Sima leaves out, nothing reaching it, on the
/// nearest node before it, then after. Also the nodes whose comments can go nowhere.
pub fn place(
    function: &sima::ast::Function,
    cx: Context,
    extras: &sima::print::Extras,
    bhav: &Bhav,
    comments: BTreeMap<u16, String>,
) -> (BTreeMap<u16, String>, Vec<u16>) {
    if comments.is_empty() {
        return (comments, Vec::new());
    }
    let every = sima::print::Extras {
        comments: (0..bhav.nodes.len() as u16).map(|n| (n, "c".to_owned())).collect(),
        ..extras.clone()
    };
    let shown: std::collections::BTreeSet<u16> = sima::print::printed_with(function, cx, &every)
        .tokens
        .iter()
        .filter_map(|t| match t.refers {
            Some(sima::print::Ref::Node(n)) if t.kind == sima::print::TokenKind::Comment => Some(n),
            _ => None,
        })
        .collect();
    let next = |n: u16| {
        let node = &bhav.nodes[n as usize];
        [node.true_target, node.false_target]
            .into_iter()
            .filter_map(|t| match bhav.target(t) {
                plumb_resources::bhav::Target::Node(m) if (m as usize) < bhav.nodes.len() => Some(m),
                _ => None,
            })
    };
    let mut out: BTreeMap<u16, String> = BTreeMap::new();
    let mut nowhere = Vec::new();
    // Moved comments go above the node's own, in node order.
    let mut moved: BTreeMap<u16, Vec<String>> = BTreeMap::new();
    for (n, text) in comments {
        if shown.contains(&n) {
            out.insert(n, text);
            continue;
        }
        let (mut seen, mut queue) = (vec![n], std::collections::VecDeque::from([n]));
        let mut found = None;
        while let Some(m) = queue.pop_front() {
            if shown.contains(&m) {
                found = Some(m);
                break;
            }
            for s in next(m) {
                if !seen.contains(&s) {
                    seen.push(s);
                    queue.push_back(s);
                }
            }
        }
        let nearest = || {
            let before = (0..n).rev().find(|m| shown.contains(m));
            before.or_else(|| (n + 1..bhav.nodes.len() as u16).find(|m| shown.contains(m)))
        };
        match found.or_else(nearest) {
            Some(m) => moved.entry(m).or_default().push(text),
            None => nowhere.push(n),
        }
    }
    for (m, texts) in moved {
        let mut text = texts.join("\n");
        if let Some(own) = out.remove(&m) {
            text = format!("{text}\n{own}");
        }
        out.insert(m, text);
    }
    (out, nowhere)
}
