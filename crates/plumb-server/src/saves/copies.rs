//! Working copies of neighbourhoods as `plumb-api` answers: make one, edit it, diff it, rebase
//! it onto the neighbourhood as it is now and discard it. Design:
//! `docs/save-editing.md#working-copies`. Nothing here writes outside the copies' directory.

use std::collections::HashMap;

use plumb_core::Package;
use plumb_save::copy::Rebased;
use plumb_save::edit::entry_of;
use plumb_save::{Edit, EditRequest, fields};

use super::*;

/// A failure of the caller's making: an edit that names no field, a value out of range, a
/// target the copy doesn't have.
fn bad<T>(e: anyhow::Error) -> Result<T> {
    bail!(BadRequest(format!("{e:#}")))
}

/// `plumb:TYPE/GROUP/INSTANCE` of a resource key.
pub(super) fn key_uri(key: &plumb_core::ResourceKey) -> String {
    format!("plumb:{}/{:08X}/{:08X}", key.type_id, key.group, key.instance)
}

impl Saves {
    /// The working copies, by neighbourhood and ID; only those of neighbourhood `hood` if given.
    pub fn copies(&self, hood: Option<&str>) -> Result<Vec<api::CopySummary>> {
        if self.saves_dir.is_none() {
            return Ok(Vec::new());
        }
        let hood = hood.map(|h| h.trim().trim_start_matches("plumb:hood/"));
        Ok(self
            .copies_dir()?
            .list()
            .iter()
            .filter(|c| hood.is_none_or(|h| c.manifest.hood.eq_ignore_ascii_case(h)))
            .map(|c| self.summary(c))
            .collect())
    }

    /// One working copy.
    pub fn copy_summary(&self, id: &str) -> Result<api::CopySummary> {
        Ok(self.summary(&self.working_copy(id)?))
    }

    /// A new working copy of the neighbourhood `address` names, the user's or a template.
    pub fn copy(&self, address: &str) -> Result<api::CopySummary> {
        let h = parse_as("hood", address)?;
        if matches!(h.hood().source, Source::Copy(_)) {
            bail!(BadRequest(
                "a working copy is made from a neighbourhood, not from another copy".into()
            ));
        }
        let folder = self.folder(h.hood())?;
        let manager = match (&folder.origin, &self.user_dir) {
            (Origin::User, Some(user)) => Some(layout::manager_package(user)),
            _ => None,
        };
        let copies = self.copies_dir()?;
        let _writing = lock(&self.writes);
        let copy = copies.create(&folder, manager.as_deref())?;
        Ok(self.summary(&copy))
    }

    /// Sets fields in working copy `id`, all or none.
    pub fn edit(&self, id: &str, requests: &[api::SaveEditRequest]) -> Result<api::SaveEdited> {
        if requests.is_empty() {
            bail!(BadRequest("no edits".into()));
        }
        let _writing = lock(&self.writes);
        let mut copy = self.working_copy(id)?;
        let asked: Vec<EditRequest> = requests
            .iter()
            .map(|r| EditRequest {
                target: r.target.clone(),
                field: r.field.clone(),
                value: r.value,
            })
            .collect();
        let made = match copy.edit(&asked) {
            Ok(m) => m,
            Err(e) => return bad(e),
        };
        let warnings = self.personality_warnings(&copy, &made);
        Ok(api::SaveEdited {
            edits: self.diffs(&copy, &made),
            warnings,
            copy: self.summary(&copy),
        })
    }

    /// The edits of working copy `id` as field diffs.
    pub fn diff(&self, id: &str) -> Result<api::SaveDiff> {
        let copy = self.working_copy(id)?;
        Ok(api::SaveDiff {
            edits: self.diffs(&copy, &copy.edits.edits),
            copy: self.summary(&copy),
        })
    }

    /// Takes a new snapshot of the neighbourhood and replays the edits whose old values it
    /// still holds; the others are dropped and listed.
    pub fn rebase(&self, id: &str) -> Result<api::SaveRebase> {
        let _writing = lock(&self.writes);
        let mut copy = self.working_copy(id)?;
        let Some((source, manager)) = self.source_of(&copy) else {
            bail!(NotFound(format!(
                "the neighbourhood {} that copy {id} was taken from isn't there any more",
                copy.manifest.hood
            )));
        };
        let Rebased { replayed, conflicts } = copy.rebase(&source, manager.as_deref())?;
        let conflicts = conflicts
            .into_iter()
            .map(|c| api::RebaseConflict {
                label: self.label_of(&copy, &c.edit),
                target: c.edit.target,
                field: c.edit.field,
                old: c.edit.old,
                new: c.edit.new,
                now: c.now,
                reason: c.reason,
            })
            .collect();
        Ok(api::SaveRebase {
            replayed: self.diffs(&copy, &replayed),
            conflicts,
            copy: self.summary(&copy),
        })
    }

    /// Deletes working copy `id`.
    pub fn discard(&self, id: &str) -> Result<api::CopySummary> {
        let _writing = lock(&self.writes);
        let copy = self.working_copy(id)?;
        let summary = self.summary(&copy);
        let dir = copy.dir.clone();
        copy.discard()?;
        lock(&self.packages).retain(|path, _| !path.starts_with(&dir));
        lock(&self.characters).retain(|path, _| !path.starts_with(&dir));
        Ok(summary)
    }

    /// The neighbourhood folder `copy` was taken from, if it is still there, with the manager
    /// package it was taken with.
    fn source_of(&self, copy: &WorkingCopy) -> Option<(HoodFolder, Option<PathBuf>)> {
        let hood = &copy.manifest.hood;
        match &copy.manifest.template {
            Some(pack) => {
                let pack = code(pack);
                let found = layout::template_hoods(&self.game_dir)
                    .into_iter()
                    .rev()
                    .find(|f| f.id == *hood && f.origin == Origin::Template { pack })?;
                Some((found, None))
            }
            None => {
                let user = self.user_dir.as_deref()?;
                let found = layout::user_hoods(user).into_iter().find(|f| f.id == *hood)?;
                Some((found, Some(layout::manager_package(user))))
            }
        }
    }

    fn summary(&self, copy: &WorkingCopy) -> api::CopySummary {
        let hood = HoodRef {
            id: copy.manifest.hood.clone(),
            sub: None,
            source: Source::User,
        };
        let source = match &copy.manifest.template {
            Some(pack) => HoodRef {
                source: Source::Template(Some(pack.clone())),
                ..hood.clone()
            },
            None => hood.clone(),
        };
        let changed = match self.source_of(copy) {
            Some((folder, manager)) => copy.changed_since(&folder, manager.as_deref()).ok(),
            // The neighbourhood is gone: every file of the snapshot is.
            None => Some(copy.manifest.files.iter().map(|f| f.path.clone()).collect()),
        };
        api::CopySummary {
            id: copy.id.clone(),
            hood: HoodRef {
                source: Source::Copy(copy.id.clone()),
                ..hood
            }
            .uri(),
            source: source.uri(),
            taken: copy.manifest.taken.clone(),
            edits: copy.edits.edits.len() as u32,
            changed_files: copy.changed_files(),
            fresh: changed.as_ref().is_some_and(Vec::is_empty),
            changed_since: changed.unwrap_or_default(),
        }
    }

    /// `edits` as field diffs in `copy`.
    fn diffs(&self, copy: &WorkingCopy, edits: &[Edit]) -> Vec<api::FieldDiff> {
        let mut packages: HashMap<String, Option<Package>> = HashMap::new();
        edits.iter().map(|e| self.diff_of(copy, e, &mut packages)).collect()
    }

    fn diff_of(
        &self,
        copy: &WorkingCopy,
        edit: &Edit,
        packages: &mut HashMap<String, Option<Package>>,
    ) -> api::FieldDiff {
        let resolved = edit.resolve().ok();
        let folder = copy.folder();
        let package = resolved.as_ref().and_then(|(address, _)| {
            let stem = address.hood().stem();
            folder.package(&stem)
        });
        let file = package
            .as_ref()
            .and_then(|p| p.path.file_name())
            .map(|n| format!("{}/{}", copy.manifest.hood, n.to_string_lossy()))
            .unwrap_or_default();
        let resource = match (&resolved, &package) {
            (Some((address, _)), Some(p)) => packages
                .entry(p.stem.clone())
                .or_insert_with(|| read::package(&p.path).ok().map(|(_, package)| package))
                .as_ref()
                .and_then(|package| entry_of(package, address).ok())
                .map(|entry| key_uri(&entry.key)),
            _ => None,
        };
        api::FieldDiff {
            target: format!("{}?copy={}", edit.target, copy.id),
            label: self.label_of(copy, edit),
            field: edit.field.clone(),
            old: edit.old,
            new: edit.new,
            resource: resource.unwrap_or_default(),
            file,
            verified: resolved.is_some_and(|(_, field)| field.verified),
        }
    }

    /// The name of the entity `edit` targets, read from the copy.
    fn label_of(&self, copy: &WorkingCopy, edit: &Edit) -> Option<String> {
        let address = edit.address().ok()?;
        let h = HoodRef {
            source: Source::Copy(copy.id.clone()),
            ..address.hood().clone()
        };
        let o = self.open(&h).ok()?;
        match address {
            Address::Sim(_, nid) => o.sim_name(nid),
            Address::Family(_, id) => o.hood.family_name(id, o.language()),
            Address::Relationship(_, a, b) => match (o.sim_name(a), o.sim_name(b)) {
                (Some(a), Some(b)) => Some(format!("{a} to {b}")),
                _ => None,
            },
            _ => None,
        }
    }

    /// Warnings for the sims whose personality `made` changed past what CAS gives an adult.
    fn personality_warnings(&self, copy: &WorkingCopy, made: &[Edit]) -> Vec<api::SaveProblem> {
        let mut out: Vec<api::SaveProblem> = Vec::new();
        for e in made.iter().filter(|e| e.field.starts_with("personality.")) {
            let Ok(Address::Sim(h, nid)) = e.address() else {
                continue;
            };
            let uri = format!("{}?copy={}", e.target, copy.id);
            if out.iter().any(|p| p.uri == uri) {
                continue;
            }
            let h = HoodRef {
                source: Source::Copy(copy.id.clone()),
                ..h
            };
            if let Ok(o) = self.open(&h)
                && let Some(w) = personality_warning(&o, nid)
            {
                out.push(w);
            }
        }
        out
    }

    /// What `check` adds for a working copy: its work files are what the edits build, every
    /// value is in its field's range and the personality totals are plausible.
    pub(super) fn check_copy(&self, o: &Opened, id: &str, problems: &mut Vec<api::SaveProblem>) {
        let Ok(copy) = self.working_copy(id) else {
            return;
        };
        if o.package.sub.is_none()
            && let Err(e) = copy.verify()
        {
            problems.push(error(o.href.uri(), &format!("{e:#}")));
        }
        let stem = o.href.stem();
        let mut personality = BTreeSet::new();
        for e in &copy.edits.edits {
            let uri = format!("{}?copy={id}", e.target);
            let (address, field) = match e.resolve() {
                Ok(found) => found,
                Err(err) => {
                    if o.package.sub.is_none() {
                        problems.push(error(uri, &format!("{err:#}")));
                    }
                    continue;
                }
            };
            if address.hood().stem() != stem {
                continue;
            }
            if let Err(err) = field.check(e.new) {
                problems.push(error(uri, &format!("{err:#}")));
            }
            if let Address::Sim(_, nid) = address
                && e.field.starts_with("personality.")
            {
                personality.insert(nid);
            }
        }
        problems.extend(personality.into_iter().filter_map(|nid| personality_warning(o, nid)));
    }
}

fn personality_warning(o: &Opened, nid: u16) -> Option<api::SaveProblem> {
    let total = fields::personality_total(o.hood.sims.get(&nid)?);
    (total > fields::PERSONALITY_TOTAL).then(|| {
        warning(
            o.href.sim(nid),
            &format!(
                "personality totals {total}, over the {} CAS gives an adult",
                fields::PERSONALITY_TOTAL
            ),
        )
    })
}
