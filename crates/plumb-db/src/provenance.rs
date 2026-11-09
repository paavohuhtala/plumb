//! Where each game package comes from: shipped by Maxis, a Maxis file replaced by a mod, or a
//! package a mod added to the game folder. Without a manifest of the shipped files, the verdict
//! comes from the signals in `docs/research/r2-game-folder-mods.md#detection-design`: known mods
//! by name, sibling copies, the pack's dominant file date, file names and the DBPF created date.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use rusqlite::params;

use crate::index::Index;
use crate::scan::USER_PACK;

/// Where a game package comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provenance {
    Maxis,
    /// A Maxis path whose contents differ from Maxis's.
    MaxisReplaced,
    /// A package Maxis didn't ship.
    Added,
    /// Signals that it isn't Maxis's, too weak to say how.
    Unknown,
}

impl Provenance {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Maxis => "maxis",
            Self::MaxisReplaced => "maxis_replaced",
            Self::Added => "added",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Maxis, Self::MaxisReplaced, Self::Added, Self::Unknown]
            .into_iter()
            .find(|p| p.as_str() == s)
    }
}

/// How sure a [`Provenance`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Confidence {
    Low,
    Medium,
    High,
}

impl Confidence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Low, Self::Medium, Self::High]
            .into_iter()
            .find(|c| c.as_str() == s)
    }
}

/// A mod known to install into the game folder, recognised by its file names.
#[derive(Debug, Clone, Copy)]
pub struct KnownMod {
    /// The name in evidence: `known_mod:<id>`.
    pub id: &'static str,
    pub name: &'static str,
    /// File or folder names, case-insensitive, `*` matching any run of characters.
    patterns: &'static [&'static str],
}

pub const KNOWN_MODS: &[KnownMod] = &[KnownMod {
    id: "cep",
    name: "Color Enable Package",
    patterns: &[
        "_EnableColorOptionsMMAT.package",
        "_EnableColorOptionsGMND.package",
        "CEP-EXTRA_*",
        "zCEP-EXTRA*",
    ],
}];

impl KnownMod {
    pub fn by_id(id: &str) -> Option<&'static KnownMod> {
        KNOWN_MODS.iter().find(|m| m.id == id)
    }

    /// Whether the file or a folder of the path `rel` matches one of the mod's names.
    fn matches(&self, rel: &str) -> bool {
        rel.split('/').any(|part| self.patterns.iter().any(|p| glob(p, part)))
    }
}

/// The known mod named in `evidence`, if any.
pub fn known_mod_of(evidence: &[String]) -> Option<&'static KnownMod> {
    evidence
        .iter()
        .find_map(|e| e.strip_prefix("known_mod:"))
        .and_then(KnownMod::by_id)
}

/// Whether the path under a pack's `TSData` is in a premade-neighbourhood folder. Those hold
/// save templates, not objects, and are judged as a group by date alone.
pub fn is_neighbourhood(rel: &str) -> bool {
    let rel = rel.to_ascii_lowercase();
    rel.starts_with("res/userdata/neighborhoods/") || rel.starts_with("res/neighborhoodtemplate/")
}

/// What [`classify`] reads of a package.
#[derive(Debug, Clone)]
pub(crate) struct Signals {
    pub pack: String,
    /// The pack's place in release order.
    pub pack_order: usize,
    pub rel: String,
    /// Seconds since the Unix epoch.
    pub mtime: i64,
    /// The DBPF header's created-date field; `None` if the header can't be read.
    pub created: Option<u32>,
    /// The whole file's hash.
    pub file_hash: Option<[u8; 16]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Verdict {
    pub provenance: Provenance,
    pub confidence: Confidence,
    pub evidence: Vec<String>,
}

const DAY: i64 = 86_400;

/// Every package's verdict, in the order given. The packages are one install's, so packs and
/// sibling copies are compared among them.
pub(crate) fn classify(packages: &[Signals]) -> Vec<Verdict> {
    // Each pack's dominant modification day, from its files outside the neighbourhood folders:
    // only where most of its files share it, else dates say nothing about the pack.
    let mut days: HashMap<&str, HashMap<i64, usize>> = HashMap::new();
    for p in packages.iter().filter(|p| !is_neighbourhood(&p.rel)) {
        *days
            .entry(&p.pack)
            .or_default()
            .entry(p.mtime.div_euclid(DAY))
            .or_default() += 1;
    }
    let dominant: HashMap<&str, i64> = days
        .into_iter()
        .filter_map(|(pack, counts)| {
            let total: usize = counts.values().sum();
            let (&day, &n) = counts.iter().max_by_key(|&(day, n)| (*n, *day))?;
            (total >= 3 && n * 2 > total).then_some((pack, day))
        })
        .collect();

    // Within a day of the dominant day: file times are UTC, the build's local.
    let outliers: Vec<bool> = packages
        .iter()
        .map(|p| {
            dominant
                .get(p.pack.as_str())
                .is_some_and(|&day| (p.mtime.div_euclid(DAY) - day).abs() > 1)
        })
        .collect();

    // Copies of one path in several packs: each path's copies as (pack order, hash), and the
    // packs whose copy has the pack's dominant date.
    let mut siblings: HashMap<String, Vec<(usize, [u8; 16])>> = HashMap::new();
    let mut dated: HashMap<String, Vec<usize>> = HashMap::new();
    for (p, &outlier) in packages.iter().zip(&outliers) {
        if is_neighbourhood(&p.rel) {
            continue;
        }
        let rel = p.rel.to_ascii_lowercase();
        if dominant.contains_key(p.pack.as_str()) && !outlier {
            dated.entry(rel.clone()).or_default().push(p.pack_order);
        }
        if let Some(hash) = p.file_hash {
            siblings.entry(rel).or_default().push((p.pack_order, hash));
        }
    }

    packages
        .iter()
        .zip(outliers)
        .map(|(p, date_outlier)| {
            if is_neighbourhood(&p.rel) {
                return if date_outlier {
                    verdict(Provenance::Unknown, Confidence::Low, vec!["date_outlier".into()])
                } else {
                    verdict(Provenance::Maxis, Confidence::Medium, Vec::new())
                };
            }
            let known = KNOWN_MODS.iter().find(|m| m.matches(&p.rel));
            let sibling_mismatch = p
                .file_hash
                .is_some_and(|hash| sibling_mismatch(&siblings[&p.rel.to_ascii_lowercase()], p.pack_order, hash));
            let file = p.rel.rsplit('/').next().unwrap_or(&p.rel);
            let name_pattern = known.is_none() && not_maxis_name(file);
            let created = p.created.is_some_and(|c| c != 0);
            // Newer than its pack, at a path another pack ships with that pack's own date: a
            // Maxis path written over. Older outliers include Maxis's own files that predate the
            // build.
            let newer = dominant
                .get(p.pack.as_str())
                .is_some_and(|&day| p.mtime.div_euclid(DAY) > day);
            let maxis_path = date_outlier
                && newer
                && dated
                    .get(&p.rel.to_ascii_lowercase())
                    .is_some_and(|packs| packs.iter().any(|&o| o != p.pack_order));

            let mut evidence = Vec::new();
            if let Some(m) = known {
                evidence.push(format!("known_mod:{}", m.id));
            }
            for (fired, name) in [
                (sibling_mismatch, "sibling_mismatch"),
                (date_outlier, "date_outlier"),
                (maxis_path, "maxis_path"),
                (name_pattern, "name_pattern"),
                (created, "writer_created_date"),
            ] {
                if fired {
                    evidence.push(name.to_owned());
                }
            }
            let (provenance, confidence) = if known.is_some() {
                (Provenance::Added, Confidence::High)
            } else if sibling_mismatch {
                // A copy dated like the rest of its pack may be Maxis's own last change.
                let dated = dominant.contains_key(p.pack.as_str()) && !date_outlier;
                let confidence = if dated { Confidence::Medium } else { Confidence::High };
                (Provenance::MaxisReplaced, confidence)
            } else if date_outlier && (name_pattern || created) {
                (Provenance::Added, Confidence::Medium)
            } else if maxis_path {
                (Provenance::MaxisReplaced, Confidence::Low)
            } else if date_outlier || name_pattern || created {
                (Provenance::Unknown, Confidence::Low)
            } else {
                (Provenance::Maxis, Confidence::Medium)
            };
            verdict(provenance, confidence, evidence)
        })
        .collect()
}

/// Whether the copy of a path in pack `order` with `hash` is a replaced one, given the path's
/// copies: most copies are one file, this one differs from it and from every other copy, and an
/// older pack has the common file. Maxis changes a file from some pack on, so the copies before
/// the change are a minority or the oldest ones, and the change is shared by the packs after it.
fn sibling_mismatch(copies: &[(usize, [u8; 16])], order: usize, hash: [u8; 16]) -> bool {
    let mut counts: HashMap<[u8; 16], usize> = HashMap::new();
    for (_, h) in copies {
        *counts.entry(*h).or_default() += 1;
    }
    let Some((&common, &n)) = counts.iter().max_by_key(|&(h, n)| (*n, *h)) else {
        return false;
    };
    let total = copies.len();
    total >= 3
        && n >= 2
        && n * 2 > total
        && hash != common
        && counts[&hash] == 1
        && copies.iter().any(|&(o, h)| o < order && h == common)
}

/// The install's templates for the [`USER_GAME_DATA`](crate::scan::USER_GAME_DATA) folders: the
/// paths under `Res/UserData`, lower case, and the files' hashes.
#[derive(Debug, Default)]
pub(crate) struct Templates {
    pub paths: HashSet<String>,
    pub hashes: HashSet<[u8; 16]>,
}

/// Where a package in one of the user-data root's game folders comes from, by the install's
/// templates: a template's bytes are Maxis's, a template's path with other bytes was rewritten by
/// the game (pet breeds are, as they are played), and any other file is the player's.
pub(crate) fn classify_user_game_data(rel: &str, file_hash: Option<[u8; 16]>, templates: &Templates) -> Verdict {
    if file_hash.is_some_and(|h| templates.hashes.contains(&h)) {
        verdict(Provenance::Maxis, Confidence::High, vec!["template_match".into()])
    } else if templates.paths.contains(&rel.to_ascii_lowercase()) {
        verdict(
            Provenance::MaxisReplaced,
            Confidence::High,
            vec!["template_changed".into()],
        )
    } else {
        verdict(Provenance::Added, Confidence::High, vec!["no_template".into()])
    }
}

fn verdict(provenance: Provenance, confidence: Confidence, evidence: Vec<String>) -> Verdict {
    Verdict {
        provenance,
        confidence,
        evidence,
    }
}

/// Whether a file name breaks Maxis's naming: Maxis names have no brackets, don't start with the
/// `_`, `~` or `z` that sort mods first, credit no creator (`(byName)`), and don't call
/// themselves fixes, hacks, mods or tweaks. Underscores, spaces and dashes are Maxis's too.
fn not_maxis_name(file: &str) -> bool {
    let stem = match file.len().checked_sub(".package".len()) {
        Some(n) if file[n..].eq_ignore_ascii_case(".package") => &file[..n],
        _ => file,
    };
    if stem.contains(['(', ')', '[', ']', '{', '}', '~', '+']) || stem.starts_with('_') {
        return true;
    }
    let chars: Vec<char> = stem.chars().collect();
    let sorts_last = chars.first() == Some(&'z')
        && chars
            .get(1)
            .is_some_and(|c| *c == 'z' || c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_');
    // `by` starting a word and followed by a capital: `_byName`, `(byName)`.
    let credit = (0..chars.len().saturating_sub(2)).any(|i| {
        chars[i] == 'b'
            && chars[i + 1] == 'y'
            && chars[i + 2].is_ascii_uppercase()
            && (i == 0 || !chars[i - 1].is_alphanumeric())
    });
    sorts_last
        || credit
        || words(stem)
            .iter()
            .any(|w| ["fix", "fixed", "hack", "mod", "tweak"].contains(&w.as_str()))
}

/// The words of a name, split at non-alphanumerics and lower-to-upper case changes, lower-cased.
fn words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if (!c.is_alphanumeric() || (prev_lower && c.is_uppercase())) && !word.is_empty() {
            out.push(std::mem::take(&mut word).to_lowercase());
        }
        if c.is_alphanumeric() {
            word.push(c);
        }
        prev_lower = c.is_lowercase() || c.is_ascii_digit();
    }
    if !word.is_empty() {
        out.push(word.to_lowercase());
    }
    out
}

/// Whether `text` matches `pattern`, case-insensitive, where `*` matches any run of characters.
fn glob(pattern: &str, text: &str) -> bool {
    let (pattern, text) = (pattern.to_ascii_lowercase(), text.to_ascii_lowercase());
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(i) => rest = &rest[i + part.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

impl Index {
    /// Judges where every game package of this index comes from and stores the verdicts. User
    /// content is left without one. Runs in the caller's write.
    pub(crate) fn classify_provenance(&self) -> Result<()> {
        let rows: Vec<(i64, Signals)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id, pack, pack_order, rel, mtime_ns / 1000000000, created, file_hash FROM package WHERE pack != ?1")?;
            let rows = stmt.query_map([USER_PACK], |r| {
                Ok((
                    r.get(0)?,
                    Signals {
                        pack: r.get(1)?,
                        pack_order: r.get(2)?,
                        rel: r.get(3)?,
                        mtime: r.get(4)?,
                        created: r.get(5)?,
                        file_hash: r.get(6)?,
                    },
                ))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let signals: Vec<Signals> = rows.iter().map(|(_, s)| s.clone()).collect();
        let verdicts = classify(&signals);
        let mut set = self
            .conn
            .prepare("UPDATE package SET provenance = ?2, confidence = ?3, evidence = ?4 WHERE id = ?1")?;
        for ((id, _), v) in rows.iter().zip(&verdicts) {
            set.execute(params![
                id,
                v.provenance.as_str(),
                v.confidence.as_str(),
                v.evidence.join(" ")
            ])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: i64 = 1_421_287_200; // 2015-01-15 02:00 UTC

    const PACKS: [&str; 6] = ["Base", "EP1", "EP2", "EP3", "SP1", "SP2"];

    fn package(pack: &str, rel: &str, mtime: i64, created: u32, hash: u8) -> Signals {
        Signals {
            pack: pack.to_owned(),
            pack_order: PACKS.iter().position(|p| *p == pack).unwrap(),
            rel: rel.to_owned(),
            mtime,
            created: Some(created),
            file_hash: Some([hash; 16]),
        }
    }

    #[test]
    fn names() {
        for name in [
            "_EnableColorOptionsMMAT.package",
            "CEP-EXTRA_BohemianSetAL(byHavelock).package",
            "LdDarcy_PieMenuTextStringsFix.package",
            "zCEP-EXTRA_Phones.package",
            "Shelf_byName.package",
            "NoMoreSnowHack.package",
            "CEP-EXTRA_OFBWindows-Fix-for-AL.package",
        ] {
            assert!(not_maxis_name(name), "{name}");
        }
        for name in [
            "CAS!.package",
            "Apartment4Flat10_Permanent.package",
            "HolidayNewYearsPartyPhoneCall_Override.package",
            "Japanese Bin.bundle.package",
            "SP5-Community-Collection.package",
            "LobbyRoom.package",
            "ModelMaterials.package",
            "Objects.package",
            "zone.package",
        ] {
            assert!(!not_maxis_name(name), "{name}");
        }
    }

    #[test]
    fn globs() {
        assert!(glob("CEP-EXTRA_*", "cep-extra_phones.package"));
        assert!(glob("zCEP-EXTRA*", "zCEP-EXTRA"));
        assert!(glob("a*b*c", "aXbYc"));
        assert!(!glob("a*b*c", "aXbY"));
        assert!(!glob(
            "_EnableColorOptionsMMAT.package",
            "x_EnableColorOptionsMMAT.package"
        ));
    }

    #[test]
    fn verdicts() {
        let later = BUILD + 3_600 * 24 * 365 * 9;
        let mut set: Vec<Signals> = (0..20)
            .map(|i| package("Base", &format!("Res/Catalog/File{i}.package"), BUILD + i, 0, i as u8))
            .collect();
        set.extend((1..5).map(|i| package(PACKS[i], "Res/GlobalLots/CAS!.package", BUILD, 0, 200)));
        // Maxis's older copy in the base game, changed from EP1 on.
        set.push(package("Base", "Res/Text/Tutorial.package", BUILD, 0, 210));
        set.extend((1..6).map(|i| package(PACKS[i], "Res/Text/Tutorial.package", BUILD, 0, 211)));
        // A copy with another date than its pack, at a path other packs ship with theirs.
        set.extend((2..6).map(|i| {
            let mtime = if i == 5 { later } else { BUILD };
            package(PACKS[i], "Res/Text/Neighborhood.package", mtime, 0, 230 + i as u8)
        }));
        // A copy unlike the older packs' but dated like its pack.
        set.extend((1..6).map(|i| package(PACKS[i], "Res/UI/Shared.package", BUILD, 0, 220 + i as u8 / 5)));
        set.push(package("SP2", "Res/GlobalLots/CAS!.package", later, 0, 201));
        set.extend((0..4).map(|i| package("SP2", &format!("Res/UI/Ui{i}.package"), BUILD, 0, 100 + i as u8)));
        set.push(package(
            "Base",
            "Res/Sims3D/_EnableColorOptionsMMAT.package",
            later,
            0,
            50,
        ));
        set.push(package("Base", "Res/Catalog/Chair(byMe).package", later, 0x295E73, 51));
        set.push(package(
            "Base",
            "Res/Catalog/Bins/Old.bundle.package",
            BUILD - 3_600 * 24 * 400,
            0,
            52,
        ));
        set.push(package(
            "Base",
            "Res/NeighborhoodTemplate/N001/N001_Neighborhood.package",
            later,
            0,
            53,
        ));
        set.push(package(
            "Base",
            "Res/UserData/Neighborhoods/N002/N002_Neighborhood.package",
            BUILD,
            0,
            54,
        ));
        let verdicts = classify(&set);
        let of = |rel: &str, pack: &str| {
            let i = set.iter().position(|s| s.rel == rel && s.pack == pack).unwrap();
            let v = &verdicts[i];
            (v.provenance, v.confidence, v.evidence.join(" "))
        };
        assert_eq!(
            of("Res/Catalog/File3.package", "Base"),
            (Provenance::Maxis, Confidence::Medium, String::new())
        );
        assert_eq!(
            of("Res/GlobalLots/CAS!.package", "EP1"),
            (Provenance::Maxis, Confidence::Medium, String::new())
        );
        assert_eq!(
            of("Res/GlobalLots/CAS!.package", "SP2"),
            (
                Provenance::MaxisReplaced,
                Confidence::High,
                "sibling_mismatch date_outlier maxis_path".into()
            )
        );
        assert_eq!(
            of("Res/Text/Neighborhood.package", "SP2"),
            (
                Provenance::MaxisReplaced,
                Confidence::Low,
                "date_outlier maxis_path".into()
            )
        );
        assert_eq!(
            of("Res/UI/Shared.package", "SP2"),
            (Provenance::MaxisReplaced, Confidence::Medium, "sibling_mismatch".into())
        );
        assert_eq!(
            of("Res/Text/Tutorial.package", "Base"),
            (Provenance::Maxis, Confidence::Medium, String::new())
        );
        assert_eq!(
            of("Res/Sims3D/_EnableColorOptionsMMAT.package", "Base"),
            (Provenance::Added, Confidence::High, "known_mod:cep date_outlier".into())
        );
        assert_eq!(
            of("Res/Catalog/Chair(byMe).package", "Base"),
            (
                Provenance::Added,
                Confidence::Medium,
                "date_outlier name_pattern writer_created_date".into()
            )
        );
        assert_eq!(
            of("Res/Catalog/Bins/Old.bundle.package", "Base"),
            (Provenance::Unknown, Confidence::Low, "date_outlier".into())
        );
        assert_eq!(
            of("Res/NeighborhoodTemplate/N001/N001_Neighborhood.package", "Base"),
            (Provenance::Unknown, Confidence::Low, "date_outlier".into())
        );
        assert_eq!(
            of("Res/UserData/Neighborhoods/N002/N002_Neighborhood.package", "Base"),
            (Provenance::Maxis, Confidence::Medium, String::new())
        );
    }
}
