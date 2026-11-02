//! `ts2 inventory`: reads every package in the install and Downloads, verifies that all
//! compressed resources decompress, and reports counts per pack and resource type.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::Result;
use rayon::prelude::*;
use ts2_core::{Package, install, refpack};

use crate::config::Config;

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct TypeStats {
    pub count: usize,
    pub compressed: usize,
    pub stored_bytes: u64,
    pub uncompressed_bytes: u64,
}

impl TypeStats {
    fn add(&mut self, other: &Self) {
        self.count += other.count;
        self.compressed += other.compressed;
        self.stored_bytes += other.stored_bytes;
        self.uncompressed_bytes += other.uncompressed_bytes;
    }
}

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct RecompressStats {
    pub checked: usize,
    /// Our output failed to decompress back to the original.
    pub failed: usize,
    /// Our output was byte-identical to the stored compressed resource.
    pub identical: usize,
    pub original_bytes: u64,
    pub ours_bytes: u64,
}

impl RecompressStats {
    fn add(&mut self, other: &Self) {
        self.checked += other.checked;
        self.failed += other.failed;
        self.identical += other.identical;
        self.original_bytes += other.original_bytes;
        self.ours_bytes += other.ours_bytes;
    }
}

#[derive(Debug, Default, serde::Serialize)]
pub struct PackageReport {
    pub source: String,
    pub path: String,
    pub file_len: u64,
    pub version: String,
    pub index_format: String,
    pub entries: usize,
    pub holes: usize,
    pub types: BTreeMap<String, TypeStats>,
    pub anomalies: BTreeMap<String, usize>,
    pub anomaly_examples: Vec<String>,
    pub decompress_errors: Vec<String>,
    pub recompress: Option<RecompressStats>,
    pub error: Option<String>,
}

struct Job {
    source: String,
    root: PathBuf,
    path: PathBuf,
}

pub fn run(config: &Config, out_dir: &Path, recompress: bool) -> Result<()> {
    let mut jobs = Vec::new();
    let packs = install::find_uc_packs(&config.game_dir);
    for installed in &packs {
        for path in install::find_packages(&installed.data_dir) {
            jobs.push(Job {
                source: installed.pack.code.to_owned(),
                root: installed.data_dir.clone(),
                path,
            });
        }
    }
    if let Some(downloads) = config.downloads_dir().filter(|d| d.is_dir()) {
        for path in install::find_packages(&downloads) {
            jobs.push(Job {
                source: "Downloads".to_owned(),
                root: downloads.clone(),
                path,
            });
        }
    }
    eprintln!("found {} packs, {} packages", packs.len(), jobs.len());

    let reports: Vec<PackageReport> = jobs.par_iter().map(|job| inspect(job, recompress)).collect();

    std::fs::create_dir_all(out_dir)?;
    std::fs::write(out_dir.join("inventory.json"), serde_json::to_string_pretty(&reports)?)?;
    let summary = summarize(&reports);
    std::fs::write(out_dir.join("inventory.md"), &summary)?;
    println!("{summary}");
    eprintln!("wrote {}", out_dir.display());
    Ok(())
}

fn inspect(job: &Job, recompress: bool) -> PackageReport {
    let mut report = PackageReport {
        source: job.source.clone(),
        path: job
            .path
            .strip_prefix(&job.root)
            .unwrap_or(&job.path)
            .display()
            .to_string()
            .replace('\\', "/"),
        file_len: std::fs::metadata(&job.path).map(|m| m.len()).unwrap_or(0),
        ..Default::default()
    };
    let package = match Package::open(&job.path) {
        Ok(p) => p,
        Err(e) => {
            report.error = Some(e.to_string());
            return report;
        }
    };
    let h = &package.header;
    report.version = format!("{}.{}", h.major_version, h.minor_version);
    report.index_format = format!(
        "{}.{} {:?}",
        h.index_major_version,
        h.index_minor_version,
        h.index_format()
    );
    report.entries = package.entries.len();
    report.holes = package.holes.len();

    for anomaly in &package.anomalies {
        let text = format!("{anomaly:?}");
        let kind = text.split(['(', ' ', '{']).next().unwrap_or(&text).to_owned();
        *report.anomalies.entry(kind).or_default() += 1;
        if report.anomaly_examples.len() < 5 {
            report.anomaly_examples.push(text);
        }
    }

    let mut recompress_stats = RecompressStats::default();
    for entry in &package.entries {
        let stats = report.types.entry(entry.key.type_id.name()).or_default();
        stats.count += 1;
        stats.stored_bytes += entry.size as u64;
        let compressed = package.is_compressed(entry);
        match package.read(entry) {
            Ok(data) => {
                stats.uncompressed_bytes += data.len() as u64;
                if compressed {
                    stats.compressed += 1;
                    if recompress {
                        check_recompress(package.raw(entry), &data, &mut recompress_stats);
                    }
                }
            }
            Err(e) => {
                if report.decompress_errors.len() < 10 {
                    report.decompress_errors.push(e.to_string());
                }
            }
        }
    }
    if recompress {
        report.recompress = Some(recompress_stats);
    }
    report
}

fn check_recompress(original: &[u8], data: &[u8], stats: &mut RecompressStats) {
    stats.checked += 1;
    stats.original_bytes += original.len() as u64;
    let Some(ours) = refpack::compress(data) else {
        stats.failed += 1;
        return;
    };
    stats.ours_bytes += ours.len() as u64;
    if refpack::decompress(&ours).as_deref() != Ok(data) {
        stats.failed += 1;
    }
    if ours == original {
        stats.identical += 1;
    }
}

#[derive(Default)]
struct SourceSummary {
    packages: usize,
    bytes: u64,
    resources: usize,
    errors: usize,
    decompress_errors: usize,
    versions: BTreeMap<String, usize>,
    index_formats: BTreeMap<String, usize>,
    anomalies: BTreeMap<String, usize>,
    types: BTreeMap<String, TypeStats>,
    recompress: RecompressStats,
}

fn summarize(reports: &[PackageReport]) -> String {
    let mut sources: Vec<(String, SourceSummary)> = Vec::new();
    let mut total = SourceSummary::default();
    for report in reports {
        if sources.last().is_none_or(|(name, _)| *name != report.source) {
            sources.push((report.source.clone(), SourceSummary::default()));
        }
        let source = &mut sources.last_mut().unwrap().1;
        for summary in [source, &mut total] {
            summary.packages += 1;
            summary.bytes += report.file_len;
            summary.resources += report.entries;
            summary.errors += report.error.is_some() as usize;
            summary.decompress_errors += report.decompress_errors.len();
            if report.error.is_none() {
                *summary.versions.entry(report.version.clone()).or_default() += 1;
                *summary.index_formats.entry(report.index_format.clone()).or_default() += 1;
            }
            for (kind, n) in &report.anomalies {
                *summary.anomalies.entry(kind.clone()).or_default() += n;
            }
            for (type_name, stats) in &report.types {
                summary.types.entry(type_name.clone()).or_default().add(stats);
            }
            if let Some(r) = &report.recompress {
                summary.recompress.add(r);
            }
        }
    }

    let mut md = String::new();
    writeln!(md, "# Package inventory\n").unwrap();
    writeln!(
        md,
        "| Source | Packages | MB | Resources | Read errors | Decompress errors | DBPF versions | Index formats |"
    )
    .unwrap();
    writeln!(md, "|---|---:|---:|---:|---:|---:|---|---|").unwrap();
    for (name, s) in sources
        .iter()
        .map(|(n, s)| (n.as_str(), s))
        .chain(std::iter::once(("**Total**", &total)))
    {
        writeln!(
            md,
            "| {name} | {} | {:.1} | {} | {} | {} | {} | {} |",
            s.packages,
            s.bytes as f64 / 1e6,
            s.resources,
            s.errors,
            s.decompress_errors,
            fmt_counts(&s.versions),
            fmt_counts(&s.index_formats),
        )
        .unwrap();
    }

    writeln!(md, "\n## Anomalies\n").unwrap();
    writeln!(md, "| Source | Anomalies |").unwrap();
    writeln!(md, "|---|---|").unwrap();
    for (name, s) in sources
        .iter()
        .map(|(n, s)| (n.as_str(), s))
        .chain(std::iter::once(("**Total**", &total)))
    {
        if !s.anomalies.is_empty() {
            writeln!(md, "| {name} | {} |", fmt_counts(&s.anomalies)).unwrap();
        }
    }

    writeln!(md, "\n## Resource types (all sources)\n").unwrap();
    writeln!(md, "| Type | Count | Compressed | Stored MB | Uncompressed MB |").unwrap();
    writeln!(md, "|---|---:|---:|---:|---:|").unwrap();
    let mut types: Vec<_> = total.types.iter().collect();
    types.sort_by_key(|(_, t)| std::cmp::Reverse(t.count));
    for (name, t) in types {
        writeln!(
            md,
            "| {name} | {} | {} | {:.2} | {:.2} |",
            t.count,
            t.compressed,
            t.stored_bytes as f64 / 1e6,
            t.uncompressed_bytes as f64 / 1e6
        )
        .unwrap();
    }

    let r = &total.recompress;
    if r.checked > 0 {
        writeln!(md, "\n## Recompression check\n").unwrap();
        writeln!(
            md,
            "{} compressed resources recompressed: {} failed, {} byte-identical to the original, size {:.1} MB vs original {:.1} MB.",
            r.checked,
            r.failed,
            r.identical,
            r.ours_bytes as f64 / 1e6,
            r.original_bytes as f64 / 1e6
        )
        .unwrap();
    }

    let failures: Vec<_> = reports
        .iter()
        .filter(|r| r.error.is_some() || !r.decompress_errors.is_empty())
        .collect();
    if !failures.is_empty() {
        writeln!(md, "\n## Failures\n").unwrap();
        for f in failures {
            let detail = f.error.clone().unwrap_or_else(|| f.decompress_errors.join("; "));
            writeln!(md, "- {} `{}`: {}", f.source, f.path, detail).unwrap();
        }
    }
    md
}

fn fmt_counts(counts: &BTreeMap<String, usize>) -> String {
    counts
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}
