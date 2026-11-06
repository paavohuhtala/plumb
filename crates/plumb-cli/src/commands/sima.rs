//! Sima for the CLI: decompiling trees in the context of a set of resources.

use std::sync::Arc;

use plumb_core::ResourceKey;
use plumb_resources::Bhav;
use plumb_source::{PackageSymbols, Resources};
use sima::library::Declarations;
use sima::print::Printed;
use sima::types::Types;
use sima_decompile::{Annotations, Decompiled, Env, OwnerEnv, Results};

/// The whole-package [`Results`] the survey decompiles with.
pub fn package_results(resources: &dyn Resources, symbols: &PackageSymbols) -> Arc<Results> {
    Arc::new(Results::new(resources, None, &|g| symbols.semiglobal_of(g)))
}

/// Decompiles a BHAV to `level` and prints it.
pub fn decompile_level(
    resources: &dyn Resources,
    symbols: &PackageSymbols,
    key: ResourceKey,
    bhav: &Bhav,
    level: u8,
) -> Printed {
    let env = OwnerEnv::for_tree(resources, symbols, key.group, key.instance);
    let d = sima_decompile::decompile_level(key.instance as u16, bhav, &env, level);
    let extras = sima::print::Extras {
        webs: d.webs.clone(),
        ..Default::default()
    };
    sima::print::printed_with(&d.function, env.context(), &extras)
}

/// What a tree is decompiled with besides its resources.
#[derive(Default)]
pub struct With {
    /// Every tree's results, such as [`package_results`].
    pub results: Option<Arc<Results>>,
    pub declarations: Option<Arc<Declarations>>,
    pub annotations: Annotations,
    /// The object types, whose fields typed objects' attributes print as.
    pub types: Option<Arc<Types>>,
}

/// The object types of a package: its semi-globals by name and the declared types.
pub fn package_types(symbols: &PackageSymbols, declarations: Option<&Declarations>) -> Arc<Types> {
    let semiglobals: Vec<(String, u32)> = symbols
        .semiglobals()
        .into_iter()
        .filter_map(|(g, n)| Some((sima::types::group_type_name(&n)?, g)))
        .collect();
    let none = Declarations::default();
    Arc::new(Types::build(declarations.unwrap_or(&none), &semiglobals, &|g| {
        symbols.attr_labels(g)
    }))
}

/// The round trip of a decompiled tree.
pub struct Checks {
    /// Whether the printed Sima parses back to the same function, comments aside, with each
    /// node expression where the printer put it.
    pub parse: Result<(), String>,
    /// Whether that compiles to a tree that does what the original does.
    pub compile: Result<(), String>,
    /// Whether the parsed function formats to text with the printout's comments, notes
    /// included, which formats to itself.
    pub format: Result<(), String>,
    /// The compiled tree's node count.
    pub nodes: usize,
    /// The nodes whose comments no statement can show, which keep a tree with comments on them
    /// `.sasm` when it converts.
    pub uncommented: usize,
}

/// [`decompile`], and with `check` the round trip through the parser and the compiler.
pub fn decompile_checked(
    resources: &dyn Resources,
    symbols: &PackageSymbols,
    key: ResourceKey,
    bhav: &Bhav,
    check: bool,
    with: &With,
) -> (Printed, Decompiled, Checks) {
    let mut env = OwnerEnv::for_tree(resources, symbols, key.group, key.instance);
    if let Some(r) = &with.results {
        env = env.with_results(r.clone());
    }
    if let Some(d) = &with.declarations {
        env = env.with_declarations(d.clone());
    }
    if let Some(t) = &with.types {
        env = env.with_types(t.clone());
    }
    let d = sima_decompile::decompile_annotated(key.instance as u16, bhav, &env, 2, &with.annotations);
    let extras = sima::print::Extras {
        webs: d.webs.clone(),
        types: with.types.clone(),
        ..Default::default()
    };
    let printed = sima::print::printed_with(&d.function, env.context(), &extras);
    let checks = if check {
        let mut checks = round_trip(&printed, &d, &env, bhav, with.types.clone());
        let every = (0..bhav.nodes.len() as u16).map(|n| (n, "c".to_owned())).collect();
        checks.uncommented = sima_source::place_comments(&d.function, env.context(), &extras, bhav, every)
            .1
            .len();
        checks
    } else {
        Checks {
            parse: Ok(()),
            compile: Ok(()),
            format: Ok(()),
            nodes: 0,
            uncommented: 0,
        }
    };
    (printed, d, checks)
}

/// Parses `printed`, the printed form of `d`, compiles it and compares the result with `bhav`.
pub fn round_trip(printed: &Printed, d: &Decompiled, env: &OwnerEnv, bhav: &Bhav, types: Option<Arc<Types>>) -> Checks {
    let text = printed.text.as_str();
    let parsed = match sima::parse::parse_with(text, env.names().clone(), types.clone()) {
        Ok(p) => p,
        Err(e) => {
            return Checks {
                parse: Err(e.to_string()),
                compile: Err("doesn't parse".to_owned()),
                format: Err("doesn't parse".to_owned()),
                nodes: 0,
                uncommented: 0,
            };
        }
    };
    let format = formats(&parsed, text, env, types);
    let printed_spans: Vec<(u32, u32)> = printed.spans.iter().map(|s| (s.start, s.end)).collect();
    let parse = match &parsed.functions[..] {
        [f] if *f == d.function => {
            // Expressions the decompiler made up, such as `let mut x = 0;`, have no node.
            let mut spans: Vec<(u32, u32)> = f
                .origins()
                .iter()
                .zip(d.function.origins())
                .filter(|(_, o)| o.node.is_some())
                .filter_map(|(o, _)| o.span)
                .collect();
            spans.sort();
            let show = |s: Option<&(u32, u32)>| {
                s.map_or("nothing".to_owned(), |&(a, b)| {
                    format!("`{}`", &text[a as usize..b as usize])
                })
            };
            match (0..spans.len().max(printed_spans.len())).find(|&i| spans.get(i) != printed_spans.get(i)) {
                None => Ok(()),
                Some(i) => Err(format!(
                    "the parser finds {} where the printer put {}",
                    show(spans.get(i)),
                    show(printed_spans.get(i))
                )),
            }
        }
        [f] => Err(first_difference(&sima::print::function(f, env.context()), text)),
        _ => Err(format!("{} functions", parsed.functions.len())),
    };
    let mut nodes = 0;
    let compile = match parsed.functions.first() {
        None => Err("no function".to_owned()),
        Some(f) => sima_compile::compile(f, &Callees(env))
            .map_err(|e| format!("compile: {}", e.message))
            .and_then(|c| {
                nodes = c.bhav.nodes.len();
                let mut exprs: Vec<(u32, u32)> = f.origins().iter().filter_map(|o| o.span).collect();
                exprs.sort();
                if c.spans.iter().any(|s| exprs.binary_search(&(s.start, s.end)).is_err()) {
                    return Err("a compiled node maps to no node expression".to_owned());
                }
                sima_compile::equiv::equivalent(bhav, &c.bhav, &|t| env.callee_args(t))
            }),
    };
    Checks {
        parse,
        compile,
        format,
        nodes,
        uncommented: 0,
    }
}

/// Whether `parsed`, read from `text`, formats to text with `text`'s comments, which parses to
/// the same function and formats to itself.
fn formats(parsed: &sima::ast::File, text: &str, env: &OwnerEnv, types: Option<Arc<Types>>) -> Result<(), String> {
    let extras = sima::print::Extras {
        types: types.clone(),
        without_notes: true,
        ..Default::default()
    };
    let once = sima::print::file_with(parsed, env.context(), &extras);
    let again = sima::parse::parse_with(&once, env.names().clone(), types)
        .map_err(|e| format!("the formatted text doesn't parse: {e}"))?;
    if again != *parsed {
        return Err("the formatted text parses to another function".to_owned());
    }
    let twice = sima::print::file_with(&again, env.context(), &extras);
    if twice != once {
        return Err(format!("formatting again changes {}", first_difference(&twice, &once)));
    }
    let sorted = |t: &str| {
        let mut c = sima::parse::comments(t);
        c.sort();
        c
    };
    if sorted(text) != sorted(&once) {
        return Err("formatting loses a comment".to_owned());
    }
    Ok(())
}

/// The trees and results the compiler takes from an environment.
struct Callees<'a, 'b>(&'a OwnerEnv<'b>);

impl sima_compile::Callees for Callees<'_, '_> {
    fn tree(&self, name: &str) -> Option<u16> {
        self.0.tree_named(name)
    }

    fn results(&self, tree: u16) -> Option<Vec<u16>> {
        let mask = self.0.result_temps(tree)?;
        (mask != 0).then(|| (0..8).filter(|k| mask & (1 << k) != 0).collect())
    }

    fn yields(&self, tree: u16) -> Option<bool> {
        self.0.callee_yields(tree)
    }

    fn wrapper(&self, name: &str) -> Option<std::sync::Arc<::sima::wrapper::Wrapper>> {
        self.0.wrapper(name)
    }
}

/// The first line where two texts differ.
fn first_difference(a: &str, b: &str) -> String {
    match a.lines().zip(b.lines()).enumerate().find(|(_, (x, y))| x != y) {
        Some((i, (x, y))) => format!("line {}: `{}` parses as `{}`", i + 1, y.trim(), x.trim()),
        None => "the trees differ, the text doesn't".to_owned(),
    }
}
