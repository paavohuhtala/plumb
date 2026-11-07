//! `plumb survey saves`: parses every save resource Plumb decodes in every neighbourhood package
//! (the install's templates, then the user's neighbourhoods, read in place and never written),
//! checks that each serialises back to its bytes, and histograms versions. It also measures how
//! sub-neighbourhood packages hold their sims' descriptions.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::Result;
use plumb_save::layout::{self, HoodFolder};
use plumb_save::{Hood, RoundTrip, read, types};
use rayon::prelude::*;

use super::merge_hist;
use crate::config::Config;

const MAX_EXAMPLES: usize = 20;

#[derive(Debug, Default, serde::Serialize)]
struct TypeStats {
    resources: usize,
    same: usize,
    differs: usize,
    failed: usize,
    /// Version → resources.
    versions: BTreeMap<String, usize>,
    /// Bytes after the decoded fields → resources.
    tails: BTreeMap<String, usize>,
    examples: Vec<String>,
}

impl TypeStats {
    fn merge(&mut self, other: Self) {
        self.resources += other.resources;
        self.same += other.same;
        self.differs += other.differs;
        self.failed += other.failed;
        merge_hist(&mut self.versions, other.versions);
        merge_hist(&mut self.tails, other.tails);
        let room = MAX_EXAMPLES.saturating_sub(self.examples.len());
        self.examples.extend(other.examples.into_iter().take(room));
    }
}

/// How a sub-neighbourhood's `SDSC`s relate to the main package's.
#[derive(Debug, Default, serde::Serialize)]
struct SubhoodStats {
    packages: usize,
    sdsc: usize,
    /// With a NID the main package also has.
    nid_in_main: usize,
    /// Of those, with the same sim ID.
    same_sim: usize,
    /// Of those, byte-identical to the main package's.
    identical: usize,
    /// With a sim ID the main package has under another NID.
    sim_under_other_nid: usize,
    /// With a sim ID the main package has, and the same person data.
    same_person_data: usize,
}

impl SubhoodStats {
    fn merge(&mut self, o: Self) {
        self.packages += o.packages;
        self.sdsc += o.sdsc;
        self.nid_in_main += o.nid_in_main;
        self.same_sim += o.same_sim;
        self.identical += o.identical;
        self.sim_under_other_nid += o.sim_under_other_nid;
        self.same_person_data += o.same_person_data;
    }
}

#[derive(Debug, Default, serde::Serialize)]
struct Corpus {
    hoods: usize,
    packages: usize,
    unreadable: Vec<String>,
    types: BTreeMap<String, TypeStats>,
    subhoods: SubhoodStats,
    /// `SDSC`s with and without a character file of their sim ID, main packages only.
    with_character: usize,
    without_character: usize,
}

impl Corpus {
    fn merge(&mut self, o: Self) {
        self.hoods += o.hoods;
        self.packages += o.packages;
        self.unreadable.extend(o.unreadable);
        for (k, v) in o.types {
            self.types.entry(k).or_default().merge(v);
        }
        self.subhoods.merge(o.subhoods);
        self.with_character += o.with_character;
        self.without_character += o.without_character;
    }
}

pub fn run(config: &Config, out_dir: &Path) -> Result<()> {
    let templates = survey(&layout::template_hoods(&config.game_dir));
    let user = config
        .user_dir
        .as_deref()
        .map(|dir| survey(&layout::user_hoods(dir)))
        .unwrap_or_default();
    std::fs::create_dir_all(out_dir)?;
    let json = serde_json::json!({ "templates": templates, "user": user });
    std::fs::write(out_dir.join("saves.json"), serde_json::to_string_pretty(&json)?)?;
    // The report lists the unreadable packages under each corpus.
    let skipped = [templates.unreadable.as_slice(), &user.unreadable].concat();
    let md = report(&[("Templates", &templates), ("User neighbourhoods", &user)]);
    std::fs::write(out_dir.join("saves.md"), &md)?;
    println!("{md}");
    let differs = [&templates, &user]
        .iter()
        .flat_map(|c| c.types.values())
        .map(|t| t.differs)
        .sum();
    super::verdict(&skipped, differs)
}

fn survey(hoods: &[HoodFolder]) -> Corpus {
    let per_hood: Vec<Corpus> = hoods.par_iter().map(survey_hood).collect();
    let mut corpus = Corpus::default();
    for c in per_hood {
        corpus.merge(c);
    }
    corpus
}

fn survey_hood(folder: &HoodFolder) -> Corpus {
    let mut corpus = Corpus {
        hoods: 1,
        ..Corpus::default()
    };
    let mut main: Option<Hood> = None;
    for p in folder.packages() {
        let package = match read::package(&p.path) {
            Ok((_, package)) => package,
            Err(e) => {
                corpus.unreadable.push(format!("{e:#}"));
                continue;
            }
        };
        corpus.packages += 1;
        let label = format!("{}/{}", folder.id, p.stem);
        for entry in &package.entries {
            let Some(name) = plumb_save::type_name(entry.key.type_id) else {
                continue;
            };
            let s = corpus.types.entry(name.to_owned()).or_default();
            s.resources += 1;
            let data = match package.read(entry) {
                Ok(d) => d,
                Err(e) => {
                    s.failed += 1;
                    s.examples.push(format!("{e}: {label} {}", entry.key));
                    continue;
                }
            };
            match plumb_save::round_trip(entry.key.type_id, &data) {
                Some(RoundTrip::Same { version }) => {
                    s.same += 1;
                    *s.versions.entry(format!("{version:#X}")).or_default() += 1;
                }
                Some(RoundTrip::Differs { version }) => {
                    s.differs += 1;
                    *s.versions.entry(format!("{version:#X}")).or_default() += 1;
                    s.examples.push(format!("round trip: {label} {}", entry.key));
                }
                Some(RoundTrip::Failed(e)) => {
                    s.failed += 1;
                    s.examples.push(format!("{e}: {label} {}", entry.key));
                }
                None => {}
            }
            if let Some(tail) = tail_len(entry.key.type_id, &data) {
                *s.tails.entry(tail.to_string()).or_default() += 1;
            }
        }
        let hood = Hood::read(&package);
        match &main {
            None => {
                let characters = plumb_save::Characters::read(&folder.character_files());
                for sdsc in hood.sims.values() {
                    if characters.get(sdsc.sim_id).is_some() {
                        corpus.with_character += 1;
                    } else {
                        corpus.without_character += 1;
                    }
                }
                main = Some(hood);
            }
            Some(main) => {
                let s = &mut corpus.subhoods;
                s.packages += 1;
                for sub in hood.sims.values() {
                    s.sdsc += 1;
                    let by_sim = main.nid_of(sub.sim_id).and_then(|nid| main.sims.get(&nid));
                    if by_sim.is_some_and(|m| m.person_data == sub.person_data) {
                        s.same_person_data += 1;
                    }
                    match main.sims.get(&sub.nid) {
                        Some(m) => {
                            s.nid_in_main += 1;
                            if m.sim_id == sub.sim_id {
                                s.same_sim += 1;
                                if m == sub {
                                    s.identical += 1;
                                }
                            }
                        }
                        None => {
                            if main.nid_of(sub.sim_id).is_some() {
                                s.sim_under_other_nid += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    for s in corpus.types.values_mut() {
        s.examples.truncate(MAX_EXAMPLES);
    }
    corpus
}

/// The length of the undecoded tail of a resource, for the types that keep one.
fn tail_len(type_id: plumb_core::TypeId, data: &[u8]) -> Option<usize> {
    Some(match type_id {
        types::SDSC => plumb_save::Sdsc::parse(data).ok()?.tail.len(),
        types::NGBH => plumb_save::Ngbh::parse(data).ok()?.tail.len(),
        types::LTXT => plumb_save::Ltxt::parse(data).ok()?.tail.len(),
        types::FAMI => plumb_save::Fami::parse(data).ok()?.tail.len(),
        types::SREL => plumb_save::Srel::parse(data).ok()?.tail.len(),
        types::IDNO => plumb_save::Idno::parse(data).ok()?.tail.len(),
        _ => return None,
    })
}

fn report(corpora: &[(&str, &Corpus)]) -> String {
    let mut md = String::from("# Save resources survey\n\n");
    for (title, c) in corpora {
        writeln!(md, "## {title}\n").unwrap();
        writeln!(md, "{} neighbourhoods, {} packages.\n", c.hoods, c.packages).unwrap();
        md.push_str("| Type | Resources | Round trip | Differs | Failed | Versions | Tail bytes |\n");
        md.push_str("|---|---|---|---|---|---|---|\n");
        for (name, s) in &c.types {
            writeln!(
                md,
                "| {name} | {} | {} | {} | {} | {} | {} |",
                s.resources,
                s.same,
                s.differs,
                s.failed,
                super::fmt_map(&s.versions),
                super::fmt_map(&s.tails)
            )
            .unwrap();
        }
        let examples: Vec<_> = c
            .types
            .iter()
            .flat_map(|(n, s)| s.examples.iter().map(move |e| (n, e)))
            .collect();
        if !examples.is_empty() {
            md.push_str("\nExamples:\n\n");
            for (name, e) in examples {
                writeln!(md, "- {name}: {e}").unwrap();
            }
        }
        let s = &c.subhoods;
        writeln!(
            md,
            "\nSub-neighbourhoods: {} packages, {} SDSCs; {} with a NID the main package has, {} of them the same sim, {} byte-identical; {} under another NID; {} with a main-package sim's person data.",
            s.packages, s.sdsc, s.nid_in_main, s.same_sim, s.identical, s.sim_under_other_nid, s.same_person_data
        )
        .unwrap();
        writeln!(
            md,
            "\nMain-package SDSCs with a character file: {}, without: {}.",
            c.with_character, c.without_character
        )
        .unwrap();
        for u in &c.unreadable {
            writeln!(md, "\nUnreadable: {u}").unwrap();
        }
        md.push('\n');
    }
    md
}
