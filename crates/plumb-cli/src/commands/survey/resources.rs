//! `plumb survey resources`: parses every non-BHAV coding resource in the corpus, checks that it
//! re-serializes to the identical bytes, and tags each one with the layout variant it uses.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::Result;
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::glob::GlobName;
use plumb_resources::scenegraph::Rcol;
use plumb_resources::str::StrFormat;
use plumb_resources::tprp::TprpBody;
use plumb_resources::trcn::TrcnBody;
use plumb_resources::ttab::{Motives, TableName, TtabBody};
use plumb_resources::txmt::Material;
use plumb_resources::{Bcon, Cpf, Glob, Objd, Objf, StrTable, Tprp, Trcn, Ttab, bin};
use rayon::prelude::*;

use super::merge_hist;
use crate::config::Config;
use crate::corpus::{self, PackageFile};

/// The types surveyed, with the CPF property sets alongside: material overrides, property sets
/// and version stamps.
const TYPES: [TypeId; 19] = [
    TypeId::CRES,
    TypeId::SHPE,
    TypeId::GMND,
    TypeId::GMDC,
    TypeId::MMAT,
    TypeId::GZPS,
    TypeId::VERS,
    TypeId::TTAB,
    TypeId::TTAS,
    TypeId::STR,
    TypeId::CTSS,
    TypeId::OBJD,
    TypeId::OBJF,
    TypeId::BCON,
    TypeId::GLOB,
    TypeId::TPRP,
    TypeId::TRCN,
    TypeId::TXMT,
    TypeId::LIGHTING_SCRIPT,
];

const MAX_EXAMPLES: usize = 20;

#[derive(Debug, Default, serde::Serialize)]
pub struct TypeStats {
    pub resources: usize,
    pub parse_errors: usize,
    pub round_trip_mismatches: usize,
    /// Layout variants and notable properties → resource count.
    pub tags: BTreeMap<String, usize>,
    pub examples: Vec<String>,
}

impl TypeStats {
    fn merge(&mut self, other: Self) {
        self.resources += other.resources;
        self.parse_errors += other.parse_errors;
        self.round_trip_mismatches += other.round_trip_mismatches;
        merge_hist(&mut self.tags, other.tags);
        let room = MAX_EXAMPLES.saturating_sub(self.examples.len());
        self.examples.extend(other.examples.into_iter().take(room));
    }
}

/// Type name → statistics.
type Stats = BTreeMap<String, TypeStats>;

fn merge(into: &mut Stats, from: Stats) {
    for (k, v) in from {
        into.entry(k).or_default().merge(v);
    }
}

pub fn run(config: &Config, out_dir: &Path) -> Result<()> {
    let files = corpus::collect(config);
    let per_file: Vec<(bool, Stats, Vec<String>)> = files
        .par_iter()
        .map(|f| {
            let (stats, skipped) = survey_package(f);
            (f.source == "Downloads", stats, skipped)
        })
        .collect();
    let (mut install, mut downloads) = (Stats::new(), Stats::new());
    let mut skipped = Vec::new();
    for (is_download, stats, unreadable) in per_file {
        merge(if is_download { &mut downloads } else { &mut install }, stats);
        skipped.extend(unreadable);
    }

    std::fs::create_dir_all(out_dir)?;
    let json = serde_json::json!({ "install": install, "downloads": downloads, "skipped": skipped });
    std::fs::write(out_dir.join("resources.json"), serde_json::to_string_pretty(&json)?)?;
    let md = report(&install, &downloads) + &super::skipped_section(&skipped);
    std::fs::write(out_dir.join("resources.md"), &md)?;
    println!("{md}");
    let mismatches = install
        .values()
        .chain(downloads.values())
        .map(|s| s.round_trip_mismatches)
        .sum();
    super::verdict(&skipped, mismatches)
}

/// The package's statistics, and the package or the resources that couldn't be read.
fn survey_package(file: &PackageFile) -> (Stats, Vec<String>) {
    let mut stats = Stats::new();
    let mut skipped = Vec::new();
    let package = match Package::open(&file.path) {
        Ok(package) => package,
        Err(e) => return (stats, vec![super::unreadable(file, None, e)]),
    };
    for entry in &package.entries {
        if !TYPES.contains(&entry.key.type_id) {
            continue;
        }
        let data = match package.read(entry) {
            Ok(data) => data,
            Err(e) => {
                skipped.push(super::unreadable(file, Some(&entry.key), e));
                continue;
            }
        };
        let s = stats.entry(entry.key.type_id.name()).or_default();
        s.resources += 1;
        let context = || format!("{} {} {}", file.source, file.relative_path(), entry.key);
        match examine(&entry.key, &data) {
            Ok((bytes, tags)) => {
                if bytes != *data {
                    s.round_trip_mismatches += 1;
                    s.examples.push(format!("round trip: {}", context()));
                }
                for tag in tags {
                    *s.tags.entry(tag).or_default() += 1;
                }
            }
            Err(e) => {
                s.parse_errors += 1;
                s.examples.push(format!("{e}: {}", context()));
            }
        }
    }
    for s in stats.values_mut() {
        s.examples.truncate(MAX_EXAMPLES);
    }
    (stats, skipped)
}

/// Parses one resource and returns its re-serialized bytes and tags.
fn examine(key: &ResourceKey, data: &[u8]) -> bin::Result<(Vec<u8>, Vec<String>)> {
    let mut tags = Vec::new();
    let bytes = match key.type_id {
        TypeId::MMAT | TypeId::GZPS | TypeId::VERS => {
            let c = Cpf::parse(data)?;
            tags.push(match &c {
                Cpf::Binary(set) => format!("binary v{}", set.version),
                Cpf::Opaque(_) => "not binary (XML?)".to_owned(),
            });
            if let Cpf::Binary(set) = &c
                && !set.trailing.is_empty()
            {
                tags.push("trailing bytes".to_owned());
            }
            c.to_bytes()
        }
        TypeId::TTAB => {
            let t = Ttab::parse(data)?;
            ttab_tags(&t, &mut tags);
            t.to_bytes()
        }
        TypeId::STR | TypeId::TTAS | TypeId::CTSS => {
            let t = StrTable::parse(data)?;
            str_tags(&t, &mut tags);
            t.to_bytes()
        }
        TypeId::OBJD => {
            let o = Objd::parse(data)?;
            tags.push(format!("version {:#X}", o.fields[0]));
            match &o.name {
                None => tags.push("no trailing name".into()),
                Some(name) if name.as_slice() != filename_bytes(&o.filename) => {
                    tags.push("trailing name differs from filename".into())
                }
                Some(_) => {}
            }
            trailing_tag(&o.trailing, &mut tags);
            o.to_bytes()
        }
        TypeId::OBJF => {
            let o = Objf::parse(data)?;
            if o.magic != plumb_resources::objf::MAGIC {
                tags.push(format!("magic {:#X}", o.magic));
            }
            if o.unknown != [0, 0] {
                tags.push("unknown words non-zero".into());
            }
            tags.push(format!("hooks {}", o.hooks.len()));
            trailing_tag(&o.trailing, &mut tags);
            o.to_bytes()
        }
        TypeId::BCON => {
            let b = Bcon::parse(data)?;
            if b.flag {
                tags.push("flag set".into());
            }
            trailing_tag(&b.trailing, &mut tags);
            b.to_bytes()
        }
        TypeId::GLOB => {
            let g = Glob::parse(data)?;
            let form = match &g.name {
                GlobName::Pascal { filler_len: 0, .. } => "pascal".to_owned(),
                GlobName::Pascal { name, filler_len } => format!("pascal + filler to {}", 1 + name.len() + filler_len),
                GlobName::CString { trailing, .. } if trailing.is_empty() => "c string".to_owned(),
                GlobName::CString { .. } => "c string + trailing".to_owned(),
                GlobName::Opaque(_) => "opaque".to_owned(),
            };
            tags.push(format!("{form}, instance {:#X}", key.instance));
            g.to_bytes()
        }
        TypeId::TPRP => {
            let t = Tprp::parse(data)?;
            match &t.body {
                TprpBody::Opaque(_) => tags.push("opaque".into()),
                TprpBody::Labels(l) => {
                    tags.push(format!("version {:#X}", l.version));
                    trailing_tag(&l.trailing, &mut tags);
                }
            }
            t.to_bytes()
        }
        TypeId::TRCN => {
            let t = Trcn::parse(data)?;
            match &t.body {
                TrcnBody::Opaque(_) => tags.push("opaque".into()),
                TrcnBody::Labels(l) => {
                    tags.push(format!("version {:#X}", l.version));
                    trailing_tag(&l.trailing, &mut tags);
                }
            }
            t.to_bytes()
        }
        TypeId::TXMT => {
            let m = Material::parse(data)?;
            txmt_tags(&m, &mut tags);
            m.to_bytes()
        }
        TypeId::CRES | TypeId::SHPE | TypeId::GMND | TypeId::GMDC => {
            let r = Rcol::parse(data)?;
            scenegraph_tags(&r, &mut tags);
            r.to_bytes()
        }
        TypeId::LIGHTING_SCRIPT => {
            text_tags(data, &mut tags);
            data.to_vec()
        }
        _ => unreachable!("only surveyed types are examined"),
    };
    Ok((bytes, tags))
}

fn scenegraph_tags(r: &Rcol, tags: &mut Vec<String>) {
    use plumb_resources::scenegraph::Block;
    tags.push(format!(
        "{} links{}",
        r.links.len(),
        if r.extended { ", extended" } else { "" }
    ));
    if !r.tail.is_empty() {
        tags.push("unknown block; the rest kept raw".into());
    }
    match r.blocks.first() {
        Some(Block::ResourceNode(b)) => tags.push(format!("cResourceNode v{}", b.version)),
        Some(Block::Shape(b)) => tags.push(format!("cShape v{}", b.version)),
        Some(Block::GeometryNode(b)) => tags.push(format!("cGeometryNode v{}", b.version)),
        Some(Block::Gmdc(b)) => tags.push(format!("cGeometryDataContainer v{}", b.version)),
        _ => tags.push("unexpected first block".into()),
    }
}

fn txmt_tags(m: &Material, tags: &mut Vec<String>) {
    tags.push(format!("version {}", m.version));
    tags.push(format!("block type {:08X}", m.block_type));
    tags.push(format!("block id {:08X}", m.block_id));
    tags.push(format!(
        "cSGResource {}, id {:X}, v{}",
        String::from_utf8_lossy(&m.resource_class),
        m.resource_id,
        m.resource_version
    ));
    tags.push(format!(
        "{} links{}",
        m.links.len(),
        if m.extended_links { ", extended" } else { "" }
    ));
    tags.push(
        match (&m.description, &m.kind, &m.properties, &m.textures) {
            (None, ..) => "ends after the name",
            (Some(_), None, ..) => "ends after the description",
            (Some(_), Some(_), None, _) => "ends after the kind",
            (Some(_), Some(_), Some(_), None) => "ends after the properties",
            _ => "complete",
        }
        .into(),
    );
    trailing_tag(&m.trailing, tags);
    let mut strings: Vec<&[u8]> = vec![&m.name];
    strings.extend(m.description.as_deref());
    strings.extend(m.kind.as_deref());
    for (k, v) in m.properties.iter().flatten() {
        strings.push(k);
        strings.push(v);
    }
    strings.extend(m.textures.iter().flatten().map(Vec::as_slice));
    if strings.iter().any(|s| std::str::from_utf8(s).is_err()) {
        tags.push("non-UTF-8 strings".into());
    }
    if strings.iter().any(|s| s.iter().any(|&b| b < 0x20 || b == 0x7F)) {
        tags.push("control characters in strings".into());
    }
    if m.description.as_ref().is_some_and(|d| *d != m.name) {
        tags.push("description differs from name".into());
    }
}

fn text_tags(data: &[u8], tags: &mut Vec<String>) {
    let crlf = data.windows(2).filter(|w| w == b"\r\n").count();
    let cr = data.iter().filter(|&&b| b == b'\r').count();
    let lf = data.iter().filter(|&&b| b == b'\n').count();
    tags.push(
        match (crlf, cr - crlf, lf - crlf) {
            (0, 0, 0) => "one line",
            (_, 0, 0) => "CRLF",
            (0, 0, _) => "LF",
            (0, _, 0) => "CR",
            _ => "mixed line endings",
        }
        .into(),
    );
    if data.ends_with(b"\n") {
        tags.push("ends with a newline".into());
    }
    if data.starts_with(&[0xEF, 0xBB, 0xBF]) {
        tags.push("UTF-8 BOM".into());
    }
    if data.contains(&0) {
        tags.push(
            if data.ends_with(&[0]) {
                "trailing NUL"
            } else {
                "NUL inside"
            }
            .into(),
        );
    }
    if std::str::from_utf8(data).is_err() {
        tags.push("not UTF-8".into());
    } else if !data.is_ascii() {
        tags.push("non-ASCII UTF-8".into());
    }
    if data
        .iter()
        .any(|&b| b < 0x20 && !matches!(b, b'\r' | b'\n' | b'\t' | 0))
    {
        tags.push("other control characters".into());
    }
    if data.is_empty() {
        tags.push("empty".into());
    }
}

fn ttab_tags(t: &Ttab, tags: &mut Vec<String>) {
    let TtabBody::Table(table) = &t.body else {
        tags.push("opaque".into());
        return;
    };
    tags.push(format!("format {:#X}", table.format));
    tags.push(
        match &table.name {
            None => "no table name",
            Some(TableName::Short(_)) => "table name, u8 length",
            Some(TableName::Long(_)) => "table name, u32 length",
        }
        .into(),
    );
    trailing_tag(&table.trailing, tags);
    if table.unknown != 0 {
        tags.push("unknown word non-zero".into());
    }
    for item in &table.interactions {
        if let Motives::Tables { human, animal } = &item.motives {
            tags.push(format!(
                "items with {} human / {} animal groups",
                human.len(),
                animal.len()
            ));
        }
    }
}

fn str_tags(t: &StrTable, tags: &mut Vec<String>) {
    tags.push(format!("format {:#06X}", t.format.code()));
    if t.format == StrFormat::Opaque(t.format.code()) {
        return;
    }
    trailing_tag(&t.trailing, tags);
    if t.entries.is_empty() {
        tags.push(format!("format {:#06X}, empty", t.format.code()));
    }
    if t.entries
        .iter()
        .any(|e| std::str::from_utf8(&e.value).is_err() || std::str::from_utf8(&e.description).is_err())
    {
        tags.push("has non-UTF-8 strings".into());
    }
    let mut last = 0;
    if t.entries.iter().any(|e| {
        let out_of_order = e.language < last;
        last = e.language;
        out_of_order
    }) {
        tags.push("languages interleaved".into());
    }
}

fn trailing_tag(trailing: &[u8], tags: &mut Vec<String>) {
    match trailing {
        [] => {}
        t if t.iter().all(|&b| b == 0xA3) => tags.push("trailing 0xA3 filler".into()),
        t if t.iter().all(|&b| b == 0) => tags.push("trailing zeros".into()),
        _ => tags.push("trailing bytes".into()),
    }
}

fn filename_bytes(filename: &bin::Filename) -> &[u8] {
    let end = filename.iter().position(|&b| b == 0).unwrap_or(filename.len());
    &filename[..end]
}

fn report(install: &Stats, downloads: &Stats) -> String {
    let mut md = String::new();
    let w = &mut md;
    writeln!(w, "# Coding resource survey\n").unwrap();
    writeln!(
        w,
        "| Type | Install | Errors | Mismatches | Downloads | Errors | Mismatches |\n|---|---:|---:|---:|---:|---:|---:|"
    )
    .unwrap();
    let empty = TypeStats::default();
    for ty in TYPES {
        let name = ty.name();
        let (a, b) = (
            install.get(&name).unwrap_or(&empty),
            downloads.get(&name).unwrap_or(&empty),
        );
        writeln!(
            w,
            "| {name} | {} | {} | {} | {} | {} | {} |",
            a.resources, a.parse_errors, a.round_trip_mismatches, b.resources, b.parse_errors, b.round_trip_mismatches
        )
        .unwrap();
    }
    for (title, stats) in [("Install", install), ("Downloads", downloads)] {
        writeln!(w, "\n## {title}").unwrap();
        for ty in TYPES {
            let Some(s) = stats.get(&ty.name()) else { continue };
            writeln!(w, "\n### {}\n", ty.name()).unwrap();
            for (tag, n) in &s.tags {
                writeln!(w, "- {tag}: {n}").unwrap();
            }
            if !s.examples.is_empty() {
                writeln!(w, "\nProblems:\n").unwrap();
                for e in &s.examples {
                    writeln!(w, "- {e}").unwrap();
                }
            }
        }
    }
    md
}
