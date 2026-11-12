//! `plumb survey lua`: reads every OLUA and GLUA resource of the corpus, plus the loose
//! `.objLua` and `.globalObjLua` files of the install, as Lua 5.0 chunks. Checks that the
//! container and the chunk write back to the same bytes and that the disassembler lists every
//! chunk, and counts what the chunks hold. A chunk the reader rejects is reported by its error,
//! not skipped.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::Result;
use lua50::{Chunk, Constant, OpCode, Proto};
use plumb_core::{Package, TypeId, install};
use plumb_resources::Olua;
use rayon::prelude::*;
use serde::Serialize;

use super::{fmt_map, merge_hist};
use crate::config::Config;
use crate::corpus::{self, PackageFile};

const MAX_EXAMPLES: usize = 20;

/// Resources and files read per source (a pack code or `Downloads`).
#[derive(Debug, Default, Clone, Serialize)]
struct Counts {
    olua: usize,
    glua: usize,
    /// Loose `.objLua` and `.globalObjLua` files holding bare chunks.
    loose: usize,
}

/// What one distinct chunk holds; the survey sums these over distinct chunks.
#[derive(Debug, Default, Clone, Serialize)]
struct ChunkStats {
    bytes: usize,
    protos: usize,
    protos_with_debug_info: usize,
    max_depth: usize,
    vararg_protos: usize,
    max_stack: usize,
    max_constants: usize,
    max_code_len: usize,
    opcodes: BTreeMap<String, usize>,
    constants: BTreeMap<String, usize>,
    /// The main function's stored source name.
    source: String,
}

#[derive(Debug, Default)]
struct Findings {
    counts: BTreeMap<String, Counts>,
    /// Container version words of package resources.
    versions: BTreeMap<u32, usize>,
    /// Distinct chunks by content hash of the chunk bytes.
    chunks: BTreeMap<u128, ChunkStats>,
    /// Container or chunk errors by kind and source, as reported.
    rejected: BTreeMap<String, usize>,
    /// Reads that didn't write back to the same bytes.
    round_trip_mismatches: usize,
    examples: Vec<String>,
    skipped: Vec<String>,
}

impl Findings {
    fn example(&mut self, text: String) {
        if self.examples.len() < MAX_EXAMPLES {
            self.examples.push(text);
        }
    }

    fn merge(&mut self, other: Findings) {
        for (source, c) in other.counts {
            let mine = self.counts.entry(source).or_default();
            mine.olua += c.olua;
            mine.glua += c.glua;
            mine.loose += c.loose;
        }
        merge_hist(&mut self.versions, other.versions);
        for (hash, stats) in other.chunks {
            self.chunks.entry(hash).or_insert(stats);
        }
        merge_hist(&mut self.rejected, other.rejected);
        self.round_trip_mismatches += other.round_trip_mismatches;
        for e in other.examples {
            self.example(e);
        }
        self.skipped.extend(other.skipped);
    }

    fn mismatches(&self) -> usize {
        self.round_trip_mismatches + self.rejected.values().sum::<usize>()
    }
}

pub fn run(config: &Config, out_dir: &Path) -> Result<()> {
    let files = corpus::collect(config);
    let mut loose = Vec::new();
    for installed in install::find_uc_packs(&config.game_dir) {
        for entry in walkdir::WalkDir::new(&installed.data_dir).into_iter().flatten() {
            let ext = entry.path().extension().map(|e| e.to_ascii_lowercase());
            if entry.file_type().is_file() && ext.is_some_and(|e| e == "objlua" || e == "globalobjlua") {
                let path = entry.path().to_owned();
                loose.push(PackageFile {
                    source: installed.pack.code.to_owned(),
                    root: installed.data_dir.clone(),
                    path,
                });
            }
        }
    }

    let mut found = Findings::default();
    let from_packages: Vec<Findings> = files.par_iter().map(survey_package).collect();
    let from_loose: Vec<Findings> = loose.par_iter().map(survey_loose).collect();
    for f in from_packages.into_iter().chain(from_loose) {
        found.merge(f);
    }

    std::fs::create_dir_all(out_dir)?;
    let summary = Summary::of(&found);
    std::fs::write(out_dir.join("lua.json"), serde_json::to_string_pretty(&summary)?)?;
    let md = report(&summary) + &super::skipped_section(&found.skipped);
    std::fs::write(out_dir.join("lua.md"), &md)?;
    println!("{md}");
    super::verdict(&found.skipped, found.mismatches())
}

fn survey_package(file: &PackageFile) -> Findings {
    let mut found = Findings::default();
    let package = match Package::open(&file.path) {
        Ok(package) => package,
        Err(e) => {
            found.skipped.push(super::unreadable(file, None, e));
            return found;
        }
    };
    for entry in &package.entries {
        let type_id = entry.key.type_id;
        if type_id != TypeId::OLUA && type_id != TypeId::GLUA {
            continue;
        }
        let data = match package.read(entry) {
            Ok(data) => data,
            Err(e) => {
                found.skipped.push(super::unreadable(file, Some(&entry.key), e));
                continue;
            }
        };
        let counts = found.counts.entry(file.source.clone()).or_default();
        if type_id == TypeId::OLUA {
            counts.olua += 1;
        } else {
            counts.glua += 1;
        }
        let context = format!("{} {} {}", file.source, file.relative_path(), entry.key);
        let olua = match Olua::parse(&data) {
            Ok(olua) => olua,
            Err(e) => {
                reject(&mut found, &file.source, "container", &e.to_string(), &context);
                continue;
            }
        };
        *found.versions.entry(olua.version).or_default() += 1;
        if olua.to_bytes() != *data {
            found.round_trip_mismatches += 1;
            found.example(format!("container round trip: {context}"));
        }
        examine(&mut found, &file.source, &olua.chunk, &context);
    }
    found
}

fn survey_loose(file: &PackageFile) -> Findings {
    let mut found = Findings::default();
    let data = match std::fs::read(&file.path) {
        Ok(data) => data,
        Err(e) => {
            found.skipped.push(super::unreadable(file, None, e));
            return found;
        }
    };
    found.counts.entry(file.source.clone()).or_default().loose += 1;
    let context = format!("{} {}", file.source, file.relative_path());
    examine(&mut found, &file.source, &data, &context);
    found
}

fn reject(found: &mut Findings, source: &str, what: &str, error: &str, context: &str) {
    *found.rejected.entry(format!("{source} {what}: {error}")).or_default() += 1;
    found.example(format!("{what}: {error}: {context}"));
}

/// Reads, rewrites and lists one chunk, and records what it holds the first time it is seen.
fn examine(found: &mut Findings, source: &str, bytes: &[u8], context: &str) {
    let chunk = match Chunk::read(bytes) {
        Ok(chunk) => chunk,
        Err(e) => {
            // Strip the byte offset from the key so equal causes group.
            reject(
                found,
                source,
                "chunk",
                &e.kind.to_string(),
                &format!("{context} (byte {})", e.offset),
            );
            return;
        }
    };
    if chunk.write() != bytes {
        found.round_trip_mismatches += 1;
        found.example(format!("chunk round trip: {context}"));
    }
    if lua50::listing(&chunk).is_empty() {
        found.round_trip_mismatches += 1;
        found.example(format!("empty listing: {context}"));
    }
    found
        .chunks
        .entry(xxhash_rust::xxh3::xxh3_128(bytes))
        .or_insert_with(|| stats(bytes.len(), &chunk));
}

fn stats(bytes: usize, chunk: &Chunk) -> ChunkStats {
    fn depth(p: &Proto) -> usize {
        1 + p.protos.iter().map(depth).max().unwrap_or(0)
    }
    let mut s = ChunkStats {
        bytes,
        max_depth: depth(&chunk.main),
        source: chunk.main.source.as_ref().map(|s| s.to_string()).unwrap_or_default(),
        ..Default::default()
    };
    chunk.main.visit(&mut |p| {
        s.protos += 1;
        s.protos_with_debug_info += p.has_debug_info() as usize;
        s.vararg_protos += p.is_vararg as usize;
        s.max_stack = s.max_stack.max(p.max_stack as usize);
        s.max_constants = s.max_constants.max(p.constants.len());
        s.max_code_len = s.max_code_len.max(p.code.len());
        for i in &p.code {
            let name = match i.op() {
                Ok(op) => op.name().to_owned(),
                Err(n) => format!("invalid({n})"),
            };
            *s.opcodes.entry(name).or_default() += 1;
        }
        for k in &p.constants {
            let tag = match k {
                Constant::Nil => "nil",
                Constant::Number(_) => "number",
                Constant::Str(_) => "string",
            };
            *s.constants.entry(tag.to_owned()).or_default() += 1;
        }
    });
    s
}

/// The report: what was read, what the distinct chunks hold, what failed.
#[derive(Debug, Serialize)]
struct Summary {
    package_resources: usize,
    loose_files: usize,
    distinct_chunks: usize,
    per_source: BTreeMap<String, Counts>,
    container_versions: BTreeMap<u32, usize>,
    /// Distinct chunks, by main-function source name.
    main_sources: BTreeMap<String, usize>,
    chunk_bytes: ChunkRange,
    protos: usize,
    protos_with_debug_info: usize,
    vararg_protos: usize,
    max_depth: usize,
    max_stack: usize,
    max_constants: usize,
    max_code_len: usize,
    opcodes: BTreeMap<String, usize>,
    constants: BTreeMap<String, usize>,
    /// Error text by source → count; the reader accepts exactly the game's chunk format.
    rejected: BTreeMap<String, usize>,
    round_trip_mismatches: usize,
    mismatches: usize,
    examples: Vec<String>,
    skipped: Vec<String>,
    verdict: &'static str,
}

#[derive(Debug, Serialize)]
struct ChunkRange {
    min: usize,
    max: usize,
    total: usize,
}

impl Summary {
    fn of(f: &Findings) -> Summary {
        let sum = |g: fn(&Counts) -> usize| f.counts.values().map(g).sum::<usize>();
        let mut s = Summary {
            package_resources: sum(|c| c.olua + c.glua),
            loose_files: sum(|c| c.loose),
            distinct_chunks: f.chunks.len(),
            per_source: f.counts.iter().map(|(k, c)| (k.clone(), c.clone())).collect(),
            container_versions: f.versions.clone(),
            main_sources: BTreeMap::new(),
            chunk_bytes: ChunkRange {
                min: f.chunks.values().map(|c| c.bytes).min().unwrap_or(0),
                max: f.chunks.values().map(|c| c.bytes).max().unwrap_or(0),
                total: f.chunks.values().map(|c| c.bytes).sum(),
            },
            protos: 0,
            protos_with_debug_info: 0,
            vararg_protos: 0,
            max_depth: 0,
            max_stack: 0,
            max_constants: 0,
            max_code_len: 0,
            opcodes: BTreeMap::new(),
            constants: BTreeMap::new(),
            rejected: f.rejected.clone(),
            round_trip_mismatches: f.round_trip_mismatches,
            mismatches: f.mismatches(),
            examples: f.examples.clone(),
            skipped: f.skipped.clone(),
            verdict: if f.skipped.is_empty() && f.mismatches() == 0 {
                "pass"
            } else {
                "fail"
            },
        };
        for c in f.chunks.values() {
            *s.main_sources.entry(c.source.clone()).or_default() += 1;
            s.protos += c.protos;
            s.protos_with_debug_info += c.protos_with_debug_info;
            s.vararg_protos += c.vararg_protos;
            s.max_depth = s.max_depth.max(c.max_depth);
            s.max_stack = s.max_stack.max(c.max_stack);
            s.max_constants = s.max_constants.max(c.max_constants);
            s.max_code_len = s.max_code_len.max(c.max_code_len);
            merge_hist(&mut s.opcodes, c.opcodes.clone());
            merge_hist(&mut s.constants, c.constants.clone());
        }
        s
    }
}

fn report(s: &Summary) -> String {
    let mut md = String::new();
    let w = &mut md;
    writeln!(w, "# Lua survey\n").unwrap();
    writeln!(
        w,
        "{} package resources and {} loose files read; {} distinct chunks ({} bytes, {} to {} each); {} mismatches. Verdict: {}.\n",
        s.package_resources,
        s.loose_files,
        s.distinct_chunks,
        s.chunk_bytes.total,
        s.chunk_bytes.min,
        s.chunk_bytes.max,
        s.mismatches,
        s.verdict
    )
    .unwrap();
    writeln!(w, "| Source | OLUA | GLUA | Loose files |\n|---|---:|---:|---:|").unwrap();
    for (source, c) in &s.per_source {
        writeln!(w, "| {source} | {} | {} | {} |", c.olua, c.glua, c.loose).unwrap();
    }
    writeln!(w, "\nContainer versions: {}", fmt_versions(&s.container_versions)).unwrap();
    writeln!(
        w,
        "\nMain function sources of distinct chunks: {}",
        fmt_map(&s.main_sources)
    )
    .unwrap();
    writeln!(
        w,
        "\n## Functions\n\n{} functions in the distinct chunks, {} with debug info, {} vararg; nesting up to {} deep; at most {} stack slots, {} constants and {} instructions in one function.",
        s.protos, s.protos_with_debug_info, s.vararg_protos, s.max_depth, s.max_stack, s.max_constants, s.max_code_len
    )
    .unwrap();
    writeln!(w, "\nConstants: {}", fmt_map(&s.constants)).unwrap();
    writeln!(w, "\n## Opcodes\n\n{}", fmt_map(&s.opcodes)).unwrap();
    let unused: Vec<&str> = OpCode::ALL
        .iter()
        .map(|o| o.name())
        .filter(|n| !s.opcodes.contains_key(*n))
        .collect();
    if !unused.is_empty() {
        writeln!(w, "\nNever used: {}", unused.join(", ")).unwrap();
    }
    if !s.rejected.is_empty() {
        writeln!(w, "\n## Rejected: {}\n", s.rejected.values().sum::<usize>()).unwrap();
        for (what, n) in &s.rejected {
            writeln!(w, "- {what}: {n}").unwrap();
        }
    }
    if !s.examples.is_empty() {
        writeln!(w, "\n## Examples\n").unwrap();
        for e in &s.examples {
            writeln!(w, "- {e}").unwrap();
        }
    }
    md
}

fn fmt_versions(v: &BTreeMap<u32, usize>) -> String {
    if v.is_empty() {
        return "none".to_owned();
    }
    v.iter()
        .map(|(k, n)| format!("{k}: {n}"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHUNK: &[u8] = include_bytes!("../../../../lua50/tests/fixtures/closures.luac");

    #[test]
    fn counts_distinct_chunks_and_rejects_the_rest() {
        let mut found = Findings::default();
        examine(&mut found, "EP3", CHUNK, "a");
        examine(&mut found, "EP4", CHUNK, "b");
        assert_eq!((found.chunks.len(), found.mismatches()), (1, 0));
        let stats = found.chunks.values().next().unwrap();
        assert_eq!((stats.protos, stats.max_depth, stats.protos_with_debug_info), (8, 4, 0));
        assert_eq!(stats.opcodes["CLOSURE"], 7);
        assert_eq!(stats.source, "=(none)");

        examine(&mut found, "Downloads", &CHUNK[..CHUNK.len() - 1], "c");
        examine(&mut found, "Downloads", b"\x1bLuaQ", "d");
        assert_eq!(found.mismatches(), 2);
        assert_eq!(found.rejected["Downloads chunk: chunk ends early"], 1);
        assert!(found.examples.iter().any(|e| e.contains("not a Lua 5.0 chunk")));
        let summary = Summary::of(&found);
        assert_eq!((summary.distinct_chunks, summary.verdict), (1, "fail"));
    }
}
