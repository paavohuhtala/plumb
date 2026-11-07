//! `plumb survey saves`: parses every save resource Plumb decodes in every neighbourhood package
//! (the install's templates, then the user's neighbourhoods, read in place and never written),
//! checks that each serialises back to its bytes, and histograms versions. It also measures how
//! sub-neighbourhood packages hold their sims' descriptions, and exercises editing: every
//! package rebuilds unchanged, every editable field of every `SDSC`, `SREL` and `FAMI` is set
//! to both ends of its range and back to a byte-identical resource, and each neighbourhood goes
//! through a working copy (edits, check, rebase, undo, discard) in a temporary folder. Nothing
//! is written to the neighbourhoods read.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Result, bail, ensure};
use plumb_api as api;
use plumb_core::Package;
use plumb_save::layout::{self, HoodFolder, Origin};
use plumb_save::{Address, Hood, HoodRef, RoundTrip, Source, edit, fields, read, rebuild, types};
use plumb_server::saves::Saves;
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

/// What editing did on the corpus.
#[derive(Debug, Default, serde::Serialize)]
struct EditStats {
    /// Packages rebuilt with no change.
    rebuilt: usize,
    /// Fields set to an end of their range and back.
    fields: usize,
    /// Fields the resource's format doesn't store, left out.
    absent: usize,
    /// Fields holding a value past their range, which the game wrote and edits leave alone.
    beyond_range: usize,
    /// Neighbourhoods taken through a working copy.
    simulations: usize,
    /// Rebuilds, field round trips and simulations that went wrong.
    mismatches: usize,
    examples: Vec<String>,
}

impl EditStats {
    fn merge(&mut self, o: Self) {
        self.rebuilt += o.rebuilt;
        self.fields += o.fields;
        self.absent += o.absent;
        self.beyond_range += o.beyond_range;
        self.simulations += o.simulations;
        self.mismatches += o.mismatches;
        let room = MAX_EXAMPLES.saturating_sub(self.examples.len());
        self.examples.extend(o.examples.into_iter().take(room));
    }

    fn fail(&mut self, what: String) {
        self.mismatches += 1;
        if self.examples.len() < MAX_EXAMPLES {
            self.examples.push(what);
        }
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
    editing: EditStats,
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
        self.editing.merge(o.editing);
        self.with_character += o.with_character;
        self.without_character += o.without_character;
    }
}

pub fn run(config: &Config, out_dir: &Path) -> Result<()> {
    let scratch = std::env::temp_dir().join(format!("plumb-survey-saves-{}", std::process::id()));
    let saves = Saves::new(&config.game_dir, config.user_dir.as_deref(), Some(&scratch));
    let template_hoods = layout::template_hoods(&config.game_dir);
    let mut templates = survey(&template_hoods);
    simulate_all(&saves, &template_hoods, &mut templates.editing);
    let mut user = Corpus::default();
    if let Some(dir) = config.user_dir.as_deref() {
        let hoods = layout::user_hoods(dir);
        user = survey(&hoods);
        simulate_all(&saves, &hoods, &mut user.editing);
    }
    let _ = std::fs::remove_dir_all(&scratch);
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
        .map(|c| c.types.values().map(|t| t.differs).sum::<usize>() + c.editing.mismatches)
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
        edit_package(&package, &label, &mut corpus.editing);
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

/// Rebuilds `package` unchanged and sets each editable field of its sims, relationships and
/// families to the ends of its range and back.
fn edit_package(package: &Package, label: &str, stats: &mut EditStats) {
    let rebuilt = rebuild::rebuild(package, &HashMap::new())
        .and_then(|bytes| Ok(Package::parse(bytes)?))
        .and_then(|after| rebuild::check_same_except(package, &after, &HashMap::new()));
    match rebuilt {
        Ok(()) => stats.rebuilt += 1,
        Err(e) => stats.fail(format!("rebuild: {label}: {e:#}")),
    }
    let editable = [
        (types::SDSC, "sim"),
        (types::SREL, "relationship"),
        (types::FAMI, "family"),
    ];
    let all = fields::all();
    for entry in &package.entries {
        let Some((_, kind)) = editable.iter().find(|(t, _)| *t == entry.key.type_id) else {
            continue;
        };
        let Ok(data) = package.read(entry) else {
            continue;
        };
        for field in all.iter().filter(|f| f.kind == *kind) {
            let Ok(old) = field.read(&data) else {
                stats.absent += 1;
                continue;
            };
            stats.fields += 1;
            if old < field.min || old > field.max {
                stats.beyond_range += 1;
            }
            // `write` itself checks that the old value put back gives the input's bytes.
            for value in [field.min, field.max] {
                let now = field.write(&data, value).and_then(|out| field.read(&out));
                if !matches!(now, Ok(v) if v == value) {
                    stats.fail(format!("{label} {} {} to {value}: {now:?}", entry.key, field.path));
                }
            }
        }
    }
}

fn simulate_all(saves: &Saves, hoods: &[HoodFolder], stats: &mut EditStats) {
    for folder in hoods {
        stats.simulations += 1;
        if let Err(e) = simulate(saves, folder) {
            let origin = match &folder.origin {
                Origin::Template { pack } => format!("{pack} "),
                _ => String::new(),
            };
            stats.fail(format!("working copy of {origin}{}: {e:#}", folder.id));
        }
    }
}

/// A working copy of `folder` with an edit of every kind of field: the copy reads back with the
/// edits and passes the same checks the neighbourhood does, rebases onto the unchanged
/// neighbourhood with every edit replayed, and setting the values back leaves no edit and no
/// changed file.
fn simulate(saves: &Saves, folder: &HoodFolder) -> Result<()> {
    let address = match &folder.origin {
        Origin::Template { pack } => format!("{}?template={pack}", folder.id),
        _ => folder.id.clone(),
    };
    let (_, package) = read::package(&folder.main_package())?;
    let hood = Hood::read(&package);
    let at = HoodRef {
        id: folder.id.clone(),
        sub: None,
        source: Source::User,
    };
    // One edit per kind of field, each to a value other than the current one.
    let mut asked: Vec<(String, String, i32, i32)> = Vec::new();
    let mut add = |target: String, field: &str| -> Result<()> {
        let address: Address = target.parse()?;
        let f = fields::find(address.kind(), field)?;
        let old = edit::read(&package, &address, &f)?;
        let new = if old == f.max { f.min } else { f.max };
        asked.push((target, field.to_owned(), old, new));
        Ok(())
    };
    // The first entity of each kind that stores the fields; older formats store fewer.
    let stores = |target: &str, names: &[&str]| -> bool {
        let Ok(address) = target.parse::<Address>() else {
            return false;
        };
        names.iter().all(|name| {
            fields::find(address.kind(), name)
                .and_then(|f| edit::read(&package, &address, &f))
                .is_ok()
        })
    };
    let sim_fields = ["skills.cooking", "personality.neat", "interests.politics"];
    if let Some(nid) = hood.sims.keys().find(|&&nid| stores(&at.sim(nid), &sim_fields)) {
        for name in sim_fields {
            add(at.sim(*nid), name)?;
        }
    }
    let relationship_fields = ["daily", "lifetime"];
    if let Some(&(a, b)) = hood
        .relationships
        .keys()
        .find(|&&(a, b)| stores(&at.relationship(a, b), &relationship_fields))
    {
        for name in relationship_fields {
            add(at.relationship(a, b), name)?;
        }
    }
    if let Some(&family) = hood.families.keys().next() {
        add(at.family(family), "funds")?;
    }
    let requests: Vec<api::SaveEditRequest> = asked
        .iter()
        .map(|(target, field, _, new)| api::SaveEditRequest {
            target: target.clone(),
            field: field.clone(),
            value: *new,
        })
        .collect();

    let errors = |check: &api::SaveCheck, copy: &str| -> Vec<String> {
        let mut errors: Vec<String> = check
            .problems
            .iter()
            .filter(|p| p.severity == api::Severity::Error)
            .map(|p| format!("{} {}", p.uri.replace(&format!("?copy={copy}"), ""), p.message))
            .collect();
        errors.sort();
        errors
    };
    let before = errors(&saves.check(&address)?, "");

    let copy = saves.copy(&address)?;
    let id = copy.id.clone();
    let worked = (|| -> Result<()> {
        ensure!(copy.fresh, "a new copy isn't fresh: {:?}", copy.changed_since);
        let done = saves.edit(&id, &requests)?;
        ensure!(
            done.copy.edits as usize == requests.len(),
            "{} edits recorded",
            done.copy.edits
        );
        let copy_address = |s: &str| format!("{s}?copy={id}");
        let after = errors(&saves.check(&copy.hood)?, &id);
        ensure!(
            after == before,
            "the copy's check differs from the neighbourhood's: {after:?} against {before:?}"
        );
        for (target, field, _, new) in &asked {
            let read_back = match target.parse::<Address>()? {
                Address::Sim(_, _) => {
                    let sheet = saves.sim(&copy_address(target), &HashMap::new())?;
                    let (group, name) = field.split_once('.').unwrap_or_default();
                    let list = match group {
                        "skills" => sheet.skills,
                        "interests" => sheet.interests,
                        _ => sheet
                            .personality
                            .into_iter()
                            .map(|t| api::SimValue {
                                name: t.name,
                                value: t.value,
                            })
                            .collect(),
                    };
                    list.into_iter().find(|v| v.name == name).map(|v| v.value)
                }
                Address::Family(_, family) => saves
                    .hood(&copy.hood)?
                    .families
                    .iter()
                    .find(|f| f.id == family)
                    .map(|f| f.funds),
                Address::Relationship(_, a, b) => {
                    let rels = saves.relationships(&copy_address(&at.sim(a)))?;
                    rels.items
                        .iter()
                        .find(|r| r.other.nid == u32::from(b))
                        .and_then(|r| r.outgoing.as_ref())
                        .map(|v| if field == "daily" { v.daily } else { v.lifetime })
                }
                _ => None,
            };
            ensure!(
                read_back == Some(*new),
                "{target} {field} reads {read_back:?}, not {new}"
            );
        }
        let rebased = saves.rebase(&id)?;
        ensure!(
            rebased.conflicts.is_empty() && rebased.replayed.len() == requests.len(),
            "rebase replayed {} of {} edits",
            rebased.replayed.len(),
            requests.len()
        );
        let undo: Vec<api::SaveEditRequest> = asked
            .iter()
            .map(|(target, field, old, _)| api::SaveEditRequest {
                target: target.clone(),
                field: field.clone(),
                value: *old,
            })
            .collect();
        let undone = saves.edit(&id, &undo)?;
        if undone.copy.edits != 0 || !undone.copy.changed_files.is_empty() {
            bail!(
                "setting the values back left {} edits and {:?}",
                undone.copy.edits,
                undone.copy.changed_files
            );
        }
        Ok(())
    })();
    let discarded = saves.discard(&id);
    worked?;
    discarded?;
    Ok(())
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
        let e = &c.editing;
        writeln!(
            md,
            "\nEditing: {} packages rebuilt unchanged, {} fields set to both ends of their range ({} not stored by their resource's format; {} hold a value past the range), {} neighbourhoods through a working copy; {} mismatches.",
            e.rebuilt, e.fields, e.absent, e.beyond_range, e.simulations, e.mismatches
        )
        .unwrap();
        for x in &e.examples {
            writeln!(md, "- {x}").unwrap();
        }
        for u in &c.unreadable {
            writeln!(md, "\nUnreadable: {u}").unwrap();
        }
        md.push('\n');
    }
    md
}
