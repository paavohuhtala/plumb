//! The decompiler half of `plumb survey lua`: every distinct chunk is decompiled and failures
//! are counted by reason. With a Lua 5.0 `luac` as the oracle, each decompiled script is also
//! compiled with `luac -s` and its bytes compared with the chunk it came from.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result};
use lua50::decompile::decompile_with;
use lua50::{Chunk, Proto};
use rayon::prelude::*;
use serde::Serialize;

/// A distinct chunk of the corpus.
#[derive(Debug, Clone)]
pub struct ChunkData {
    pub bytes: Vec<u8>,
    /// The names of the scripts holding it.
    pub names: BTreeSet<String>,
    /// Whether the newest pack's `ObjectScripts.package` holds it: the game loads those.
    pub live: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct DecompileSummary {
    pub chunks: usize,
    pub live_chunks: usize,
    pub decompiled: usize,
    /// With an oracle: chunks whose recompiled bytes equal the original.
    pub oracle_identical: Option<usize>,
    pub live_failures: usize,
    /// Decompile failures by reason, with chunk, function and instruction of the first few.
    pub failures: BTreeMap<String, (usize, Vec<String>)>,
    /// Oracle compile errors and differences, per chunk, live ones first.
    pub oracle_problems: Vec<String>,
}

enum Outcome {
    Identical,
    CompileError(String),
    Differs(String),
}

struct Item {
    hash: u128,
    label: String,
    live: bool,
    source: Result<String, lua50::decompile::DecompileError>,
}

pub fn run(chunks: &BTreeMap<u128, ChunkData>, oracle: Option<&Path>, out_dir: &Path) -> Result<DecompileSummary> {
    let mut items: Vec<Item> = chunks
        .par_iter()
        .map(|(&hash, data)| {
            let label = label(hash, data);
            let source = std::panic::catch_unwind(|| match Chunk::read(&data.bytes) {
                Ok(chunk) => decompile_with(&chunk, Some(&label)),
                Err(_) => Err(lua50::decompile::DecompileError {
                    function: "main".to_owned(),
                    pc: 0,
                    reason: "chunk does not read",
                }),
            })
            .unwrap_or(Err(lua50::decompile::DecompileError {
                function: "main".to_owned(),
                pc: 0,
                reason: "the decompiler panicked",
            }));
            Item {
                hash,
                label,
                live: data.live,
                source,
            }
        })
        .collect();
    // Live chunks first, so a report that is cut short keeps the ones that matter.
    items.sort_by_key(|i| (!i.live, i.label.clone()));

    let mut summary = DecompileSummary {
        chunks: items.len(),
        live_chunks: items.iter().filter(|i| i.live).count(),
        ..Default::default()
    };
    for item in &items {
        match &item.source {
            Ok(_) => summary.decompiled += 1,
            Err(e) => {
                let (count, list) = summary.failures.entry(e.reason.to_owned()).or_default();
                *count += 1;
                if list.len() < 5 {
                    list.push(format!("{} ({} at {})", item.label, e.function, e.pc));
                }
                if item.live {
                    summary.live_failures += 1;
                }
            }
        }
    }

    if let Some(luac) = oracle {
        let dir = out_dir.join("lua-decompiled");
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let work = out_dir.join("lua-decompiled-work");
        std::fs::create_dir_all(&work)?;
        let outcomes: Vec<(usize, Outcome)> = items
            .par_iter()
            .enumerate()
            .filter_map(|(n, item)| {
                let source = item.source.as_ref().ok()?;
                Some((n, check(luac, &dir, &work, item, source, &chunks[&item.hash].bytes)))
            })
            .collect();
        let _ = std::fs::remove_dir_all(&work);
        let mut identical = 0;
        for (n, outcome) in outcomes {
            let item = &items[n];
            let tag = if item.live { "live" } else { "dead" };
            match outcome {
                Outcome::Identical => identical += 1,
                Outcome::CompileError(e) => {
                    summary
                        .oracle_problems
                        .push(format!("{tag} {}: does not compile: {e}", item.label));
                    if item.live {
                        summary.live_failures += 1;
                    }
                }
                Outcome::Differs(d) => {
                    summary
                        .oracle_problems
                        .push(format!("{tag} {}: differs: {d}", item.label));
                    if item.live {
                        summary.live_failures += 1;
                    }
                }
            }
        }
        summary.oracle_identical = Some(identical);
    }
    Ok(summary)
}

/// The script's name, or the hash of a chunk that has none, as a file name stem.
fn label(hash: u128, data: &ChunkData) -> String {
    let short = format!("{:08x}", (hash >> 96) as u32);
    match data.names.iter().next() {
        Some(name) => {
            let safe: String = name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            format!("{safe}.{short}")
        }
        None => short,
    }
}

fn check(luac: &Path, dir: &Path, work: &Path, item: &Item, source: &str, original: &[u8]) -> Outcome {
    let lua: PathBuf = dir.join(format!("{}.lua", item.label));
    if std::fs::write(&lua, source).is_err() {
        return Outcome::CompileError("cannot write the script".to_owned());
    }
    let out = work.join(format!("{}.luac", item.label));
    let run = match Command::new(luac).arg("-s").arg("-o").arg(&out).arg(&lua).output() {
        Ok(run) => run,
        Err(e) => return Outcome::CompileError(format!("cannot run luac: {e}")),
    };
    if !run.status.success() {
        let err = String::from_utf8_lossy(&run.stderr);
        return Outcome::CompileError(err.lines().next().unwrap_or("").trim().to_owned());
    }
    let Ok(bytes) = std::fs::read(&out) else {
        return Outcome::CompileError("luac wrote nothing".to_owned());
    };
    if bytes == original {
        return Outcome::Identical;
    }
    match (Chunk::read(original), Chunk::read(&bytes)) {
        (Ok(a), Ok(b)) => {
            Outcome::Differs(first_difference(&a.main, &b.main, "main").unwrap_or_else(|| "bytes".to_owned()))
        }
        _ => Outcome::Differs("the recompiled chunk does not read".to_owned()),
    }
}

/// The first field that differs between the original and the recompiled function, depth first.
fn first_difference(a: &Proto, b: &Proto, path: &str) -> Option<String> {
    if a.line_defined != b.line_defined {
        return Some(format!("{path}: line {} vs {}", a.line_defined, b.line_defined));
    }
    if (a.num_upvalues, a.num_params, a.is_vararg) != (b.num_upvalues, b.num_params, b.is_vararg) {
        return Some(format!("{path}: upvalues, parameters or vararg"));
    }
    if a.max_stack != b.max_stack {
        return Some(format!("{path}: max_stack {} vs {}", a.max_stack, b.max_stack));
    }
    if let Some(i) = (0..a.constants.len().max(b.constants.len())).find(|&i| a.constants.get(i) != b.constants.get(i)) {
        let show = |p: &Proto| match p.constants.get(i) {
            Some(k) => lua50::disasm::constant(k),
            None => "missing".to_owned(),
        };
        return Some(format!("{path}: constant {i} {} vs {}", show(a), show(b)));
    }
    if let Some(pc) = (0..a.code.len().max(b.code.len())).find(|&pc| a.code.get(pc) != b.code.get(pc)) {
        let show = |p: &Proto| {
            if pc < p.code.len() {
                lua50::disasm::instruction(p, pc)
            } else {
                "missing".to_owned()
            }
        };
        return Some(format!(
            "{path}: code at {}: {} vs {}",
            pc + 1,
            show(a).split_whitespace().collect::<Vec<_>>().join(" "),
            show(b).split_whitespace().collect::<Vec<_>>().join(" ")
        ));
    }
    if a.protos.len() != b.protos.len() {
        return Some(format!(
            "{path}: {} nested functions vs {}",
            a.protos.len(),
            b.protos.len()
        ));
    }
    for (i, (x, y)) in a.protos.iter().zip(&b.protos).enumerate() {
        if let Some(d) = first_difference(x, y, &format!("{path}.{i}")) {
            return Some(d);
        }
    }
    None
}

pub fn report(s: &DecompileSummary, oracle: bool) -> String {
    let mut md = String::new();
    let w = &mut md;
    writeln!(w, "\n## Decompiler\n").unwrap();
    writeln!(
        w,
        "{} of {} distinct chunks decompiled ({} live, {} of them failing{}).\n",
        s.decompiled,
        s.chunks,
        s.live_chunks,
        s.live_failures,
        match s.oracle_identical {
            Some(n) => format!("; {n} recompile to the same bytes with the oracle"),
            None if oracle => String::new(),
            None => "; no oracle given".to_owned(),
        }
    )
    .unwrap();
    if !s.failures.is_empty() {
        writeln!(w, "Decompile failures by reason:\n").unwrap();
        for (reason, (count, examples)) in &s.failures {
            writeln!(w, "- {reason}: {count}, e.g. {}", examples.join("; ")).unwrap();
        }
    }
    if !s.oracle_problems.is_empty() {
        writeln!(w, "\nOracle problems ({}):\n", s.oracle_problems.len()).unwrap();
        for p in s.oracle_problems.iter().take(40) {
            writeln!(w, "- {p}").unwrap();
        }
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closures() -> Chunk {
        Chunk::read(include_bytes!("../../../../lua50/tests/fixtures/closures.luac")).unwrap()
    }

    #[test]
    fn names_the_first_difference_by_function_and_field() {
        let a = closures();
        assert_eq!(first_difference(&a.main, &a.main, "main"), None);

        let mut b = closures();
        b.main.protos[0].max_stack += 1;
        assert_eq!(
            first_difference(&a.main, &b.main, "main").as_deref(),
            Some("main.0: max_stack 3 vs 4")
        );

        let mut b = closures();
        b.main.protos[2].protos[0].line_defined += 1;
        assert!(
            first_difference(&a.main, &b.main, "main")
                .unwrap()
                .starts_with("main.2.0: line ")
        );

        let mut b = closures();
        b.main.constants[0] = lua50::Constant::Number(7.0);
        assert!(
            first_difference(&a.main, &b.main, "main")
                .unwrap()
                .starts_with("main: constant 0 ")
        );

        let mut b = closures();
        b.main.code[1] = lua50::Instruction::abc(lua50::OpCode::Move, 1, 2, 0);
        let d = first_difference(&a.main, &b.main, "main").unwrap();
        assert!(d.starts_with("main: code at 2: ") && d.contains("MOVE 1 2"), "{d}");
    }

    #[test]
    fn counts_failures_by_reason_and_live_ones_decide() {
        let mut chunks = BTreeMap::new();
        let mut bad = closures();
        bad.main
            .code
            .insert(0, lua50::Instruction::asbx(lua50::OpCode::Jmp, 0, 5));
        chunks.insert(
            1,
            ChunkData {
                bytes: bad.write(),
                names: ["Bad".to_owned()].into(),
                live: true,
            },
        );
        chunks.insert(
            2,
            ChunkData {
                bytes: closures().write(),
                names: BTreeSet::new(),
                live: false,
            },
        );
        let done = run(&chunks, None, Path::new("unused")).unwrap();
        assert_eq!(
            (done.chunks, done.live_chunks, done.decompiled, done.live_failures),
            (2, 1, 1, 1)
        );
        assert_eq!(done.failures.len(), 1);
        let (count, examples) = done.failures.values().next().unwrap();
        assert!(*count == 1 && examples[0].starts_with("Bad."), "{examples:?}");
        assert!(report(&done, false).contains("1 of 2 distinct chunks decompiled (1 live, 1 of them failing"));
    }
}
