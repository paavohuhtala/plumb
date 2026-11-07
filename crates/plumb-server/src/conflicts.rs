//! Conflicts between installed mods, grouped by the set of mods involved, with each group's
//! category and the patch, if one of its packages looks like a fix of another.
//! The rules are described in docs/mod-conflicts.md.

use std::collections::{BTreeMap, HashMap};

use anyhow::Result;
use plumb_api as api;
use plumb_core::TypeId;
use plumb_db::Index;

use crate::cache::At;
use crate::mods::{Copies, Key};

/// What a resource of type `t` does in game. The one place types are sorted into categories.
pub fn category(t: TypeId) -> api::ConflictCategory {
    use api::ConflictCategory::*;
    const OLUA: TypeId = TypeId(0x9012_468B);
    const GLUA: TypeId = TypeId(0x9012_468A);
    // The four scenegraph light types: ambient, directional, point and spot.
    const LIGHTS: [TypeId; 4] = [
        TypeId(0xC9C8_1B9B),
        TypeId(0xC9C8_1BA3),
        TypeId(0xC9C8_1BA9),
        TypeId(0xC9C8_1BAD),
    ];
    const BEHAVIOUR: &[TypeId] = &[
        TypeId::BHAV,
        TypeId::BCON,
        TypeId::OBJD,
        TypeId::OBJF,
        TypeId::TTAB,
        TypeId::TPRP,
        TypeId::TRCN,
        TypeId::GLOB,
        TypeId::SLOT,
        TypeId::fourcc(b"NREF"),
        TypeId::fourcc(b"FCNS"),
        OLUA,
        GLUA,
    ];
    const VISUAL: &[TypeId] = &[
        TypeId::GMDC,
        TypeId::GMND,
        TypeId::CRES,
        TypeId::SHPE,
        TypeId::TXMT,
        TypeId::TXTR,
        TypeId::LIFO,
        TypeId::MMAT,
        TypeId::ANIM,
        TypeId::THREE_IDR,
        TypeId::GZPS,
        TypeId::AGED,
    ];
    // Lighting override scripts: which lights an object's light sources create.
    const LIGHTING_SCRIPT: TypeId = TypeId(0xADEE_8D84);
    const TEXT: &[TypeId] = &[TypeId::STR, TypeId::CTSS, TypeId::TTAS, TypeId::fourcc(b"CATS")];
    if BEHAVIOUR.contains(&t) {
        Behaviour
    } else if VISUAL.contains(&t) || LIGHTS.contains(&t) || t == LIGHTING_SCRIPT {
        Visual
    } else if TEXT.contains(&t) {
        Text
    } else {
        Other
    }
}

/// Every conflict whose copies differ, grouped by the set of packages carrying the key.
pub fn groups(index: &Index, scan: &At<Copies>) -> Result<api::ConflictGroups> {
    let c = Copies::at(index, scan)?;
    let duplicates = c.conflicting().filter(|(_, _, identical)| *identical).count() as u32;
    let groups = plan(&c)
        .into_iter()
        .map(|g| {
            Ok(api::ConflictGroup {
                items: g
                    .keys
                    .iter()
                    .map(|k| c.item(index, &c.by_key[k], false))
                    .collect::<Result<_>>()?,
                packages: g.packages,
                folder: g.folder,
                patch: g.patch,
                categories: g.categories,
            })
        })
        .collect::<Result<_>>()?;
    Ok(api::ConflictGroups { groups, duplicates })
}

/// The conflicts whose copies are all identical, by key, `limit` from `offset`.
pub fn duplicates(index: &Index, scan: &At<Copies>, offset: usize, limit: usize) -> Result<api::ConflictPage> {
    let c = Copies::at(index, scan)?;
    let mut keys: Vec<(&Key, &[usize])> = c
        .conflicting()
        .filter(|(_, _, identical)| *identical)
        .map(|(k, copies, _)| (k, copies))
        .collect();
    keys.sort_by_key(|(k, _)| **k);
    let total = keys.len() as u32;
    let items = keys
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|(_, copies)| c.item(index, copies, true))
        .collect::<Result<_>>()?;
    Ok(api::ConflictPage { items, total })
}

/// A group before its keys are turned into API items.
pub(crate) struct Group {
    pub packages: Vec<String>,
    pub folder: Option<String>,
    pub patch: Option<api::ConflictPatch>,
    pub categories: Vec<api::ConflictCategory>,
    /// The keys, by category and then key.
    pub keys: Vec<Key>,
}

/// One package as the grouping and classifier see it.
struct Package<'a> {
    path: &'a str,
    rel: &'a str,
    position: i64,
    entries: u32,
    size: u64,
    /// Its entries, as indices into [`Copies::entries`].
    indices: Vec<usize>,
}

/// Groups the conflicts in `c` whose copies differ, accidents first.
pub(crate) fn plan(c: &Copies) -> Vec<Group> {
    let mut packages: HashMap<&str, Package> = HashMap::new();
    // Per scope, the entries each package has in it.
    let mut scopes: HashMap<i64, HashMap<&str, u32>> = HashMap::new();
    for (i, e) in c.entries.iter().enumerate() {
        let p = packages.entry(&e.package).or_insert_with(|| Package {
            path: &e.package,
            rel: &e.rel,
            position: e.position,
            entries: 0,
            size: c.sizes.get(&e.package).copied().unwrap_or(0),
            indices: Vec::new(),
        });
        p.entries += 1;
        p.indices.push(i);
        *scopes
            .entry(crate::mods::key(e).1)
            .or_default()
            .entry(&e.package)
            .or_default() += 1;
    }
    // A scope's owner holds most of the user entries in it.
    let owners: HashMap<i64, &str> = scopes
        .iter()
        .filter_map(|(&scope, counts)| {
            let total: u32 = counts.values().sum();
            counts.iter().find(|(_, n)| **n * 2 > total).map(|(&p, _)| (scope, p))
        })
        .collect();

    let mut sets: BTreeMap<Vec<&str>, Vec<(&Key, &[usize])>> = BTreeMap::new();
    for (k, copies, identical) in c.conflicting() {
        if identical {
            continue;
        }
        let mut set: Vec<&str> = copies.iter().map(|&i| c.entries[i].package.as_str()).collect();
        set.sort_by_key(|p| (packages[p].position, *p));
        sets.entry(set).or_default().push((k, copies));
    }

    let mut groups: Vec<Group> = sets
        .into_iter()
        .map(|(set, mut keys)| {
            let members: Vec<&Package> = set.iter().map(|p| &packages[p]).collect();
            let group_scopes: Vec<i64> = keys.iter().map(|(k, _)| k.1).collect();
            let base = *members
                .iter()
                .max_by_key(|p| {
                    let own: u32 = group_scopes
                        .iter()
                        .map(|s| scopes[s].get(p.path).copied().unwrap_or(0))
                        .sum();
                    (own, p.entries, p.size, std::cmp::Reverse(p.path))
                })
                .expect("a group has packages");
            let winners: Vec<&str> = keys
                .iter()
                .map(|(_, copies)| c.entries[copies[0]].package.as_str())
                .collect();
            let mut patches: Vec<api::ConflictPatch> = members
                .iter()
                .filter(|p| p.path != base.path)
                .filter_map(|p| {
                    let signals = classify(base, p, overlap(c, &owners, base, p))?;
                    Some(api::ConflictPatch {
                        patch: p.path.to_owned(),
                        base: base.path.to_owned(),
                        applies: winners.iter().all(|w| *w == p.path),
                        signals,
                    })
                })
                .collect();
            // Of several, the one that applies, else the one loading last.
            let count = patches.len();
            patches.sort_by_key(|p| (p.applies, packages[p.patch.as_str()].position));
            if let Some(chosen) = patches.last_mut()
                && count > 1
            {
                chosen.signals.push(format!("one of {count} patches of its base here"));
            }
            keys.sort_by_key(|(k, _)| (category(TypeId(k.0)), **k));
            let mut categories: Vec<api::ConflictCategory> = keys.iter().map(|(k, _)| category(TypeId(k.0))).collect();
            categories.dedup();
            Group {
                folder: folder(members.iter().map(|p| p.rel)),
                packages: set.iter().map(|p| (*p).to_owned()).collect(),
                patch: patches.pop(),
                categories,
                keys: keys.into_iter().map(|(k, _)| *k).collect(),
            }
        })
        .collect();
    groups.sort_by(|a, b| {
        let applied = |g: &Group| g.patch.as_ref().is_some_and(|p| p.applies);
        applied(a)
            .cmp(&applied(b))
            .then_with(|| a.categories.first().cmp(&b.categories.first()))
            .then_with(|| b.keys.len().cmp(&a.keys.len()))
            .then_with(|| a.packages.cmp(&b.packages))
    });
    groups
}

/// What a package shares with its base.
#[derive(Debug, Clone, Copy)]
struct Overlap {
    /// Its keys the base also carries.
    shared: u32,
    /// Of those, the ones in a group the base owns and the game doesn't have.
    in_base_group: u32,
}

fn overlap(c: &Copies, owners: &HashMap<i64, &str>, base: &Package, p: &Package) -> Overlap {
    let mut o = Overlap {
        shared: 0,
        in_base_group: 0,
    };
    for &i in &p.indices {
        let e = &c.entries[i];
        if e.hash.is_none() || !c.live(e).iter().any(|&j| c.entries[j].package == base.path) {
            continue;
        }
        o.shared += 1;
        if e.game.is_none() && owners.get(&crate::mods::key(e).1) == Some(&base.path) {
            o.in_base_group += 1;
        }
    }
    o
}

/// Why `p` is a patch of `base`, or `None` if it isn't one. A patch is smaller than its base,
/// and either named as a fix, or made mostly of its base's resources, in the base's own group or
/// under a name containing the base's.
fn classify(base: &Package, p: &Package, o: Overlap) -> Option<Vec<String>> {
    let smaller = p.entries * 2 <= base.entries && p.size < base.size;
    if !smaller {
        return None;
    }
    let words = words(stem(p.path));
    let base_words = words_of_note(stem(base.path));
    let named = words.iter().find_map(|w| fix_word(w));
    let same_name = stem(p.path).eq_ignore_ascii_case(stem(base.path));
    // Same-named packages share a local group; they are usually copies or versions of one mod.
    if same_name && named.is_none() {
        return None;
    }
    let names_base = !same_name && !base_words.is_empty() && base_words.iter().all(|w| words.contains(w));
    let mostly = o.shared * 4 >= p.entries * 3;
    let in_group = o.in_base_group * 2 > o.shared;
    if named.is_none() && !(mostly && (in_group || names_base)) {
        return None;
    }
    let mut signals = vec!["smaller than its base".to_owned()];
    if let Some(named) = named {
        signals.push(format!("named as {named}"));
    }
    if names_base {
        signals.push("named after its base".to_owned());
    }
    if mostly {
        signals.push("mostly its base's resources".to_owned());
    }
    if in_group {
        signals.push("in its base's own group".to_owned());
    }
    if parent(p.rel) == parent(base.rel) {
        signals.push("in its base's folder".to_owned());
    }
    Some(signals)
}

/// What a word in a package name says it is, if it marks a fix.
fn fix_word(w: &str) -> Option<&'static str> {
    Some(match w {
        "fix" | "fixed" | "fixes" | "hotfix" | "bugfix" => "a fix",
        "patch" | "patched" => "a patch",
        "update" | "updated" => "an update",
        "tweak" | "tweaked" => "a tweak",
        _ => return None,
    })
}

/// The file name without `.package` or `.bundle.package`.
fn stem(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    let cut = [".bundle.package", ".package"]
        .iter()
        .find(|s| lower.ends_with(*s))
        .map_or(0, |s| s.len());
    &name[..name.len() - cut]
}

/// The lower-cased words of a name, split at punctuation, case changes and digits:
/// `ld_BrightCASFix` is `ld`, `bright`, `cas`, `fix`.
fn words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut out = Vec::new();
    let mut word = String::new();
    for (i, &ch) in chars.iter().enumerate() {
        if !ch.is_alphanumeric() {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            continue;
        }
        if let Some(&prev) = i.checked_sub(1).and_then(|j| chars.get(j)) {
            let next_lower = chars.get(i + 1).is_some_and(|c| c.is_lowercase());
            let split = (prev.is_lowercase() && ch.is_uppercase())
                || (prev.is_uppercase() && ch.is_uppercase() && next_lower)
                || (prev.is_alphabetic() && ch.is_numeric())
                || (prev.is_numeric() && ch.is_alphabetic());
            if split && !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
        }
        word.extend(ch.to_lowercase());
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// The words of a name worth matching: three letters or more, not digits.
fn words_of_note(name: &str) -> Vec<String> {
    words(name)
        .into_iter()
        .filter(|w| w.chars().count() >= 3 && !w.chars().all(char::is_numeric))
        .collect()
}

fn parent(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The folder the packages at `rels` (paths under the user folder) share, under Downloads when
/// they are in it.
fn folder<'a>(rels: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut common: Option<Vec<&str>> = None;
    for rel in rels {
        let dirs: Vec<&str> = parent(rel).split('/').filter(|d| !d.is_empty()).collect();
        common = Some(match common {
            None => dirs,
            Some(c) => c
                .into_iter()
                .zip(dirs)
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a)
                .collect(),
        });
    }
    let mut common = common?;
    if common.first().is_some_and(|d| d.eq_ignore_ascii_case("Downloads")) {
        common.remove(0);
    }
    (!common.is_empty()).then(|| common.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plumb_db::UserEntry;

    const GAME_GROUP: i64 = 0x7FD4_6CD0;

    /// Synthetic packages: name, entries as (type, scope, instance, content byte, in the game).
    struct Install {
        entries: Vec<UserEntry>,
        sizes: HashMap<String, u64>,
    }

    impl Install {
        fn new() -> Self {
            Self {
                entries: Vec::new(),
                sizes: HashMap::new(),
            }
        }

        /// Adds a package at the next load position, its size a kilobyte per entry.
        fn package(&mut self, rel: &str, entries: &[(TypeId, i64, u32, u8, bool)]) -> &mut Self {
            let position = self.sizes.len() as i64;
            let path = format!("U:/user/{rel}");
            self.sizes.insert(path.clone(), 1024 * entries.len() as u64);
            for (idx, &(type_id, scope, instance, content, game)) in entries.iter().enumerate() {
                self.entries.push(UserEntry {
                    package: path.clone(),
                    rel: rel.to_owned(),
                    position,
                    idx: idx as i64,
                    type_id,
                    scope,
                    instance,
                    resource: 0,
                    hash: Some([content; 16]),
                    game: game.then(|| ("G:/game/objects.package".to_owned(), Some([0; 16]))),
                });
            }
            self
        }

        fn plan(&self) -> (Copies, Vec<Group>) {
            let c = Copies::new(self.entries.clone(), self.sizes.clone());
            let groups = plan(&c);
            (c, groups)
        }
    }

    /// `n` entries of their own, in group `scope`, from instance `from`.
    fn own(n: u32, scope: i64, from: u32) -> Vec<(TypeId, i64, u32, u8, bool)> {
        (0..n).map(|i| (TypeId::TXTR, scope, from + i, 1, false)).collect()
    }

    fn names(g: &Group) -> Vec<&str> {
        g.packages.iter().map(|p| p.rsplit('/').next().unwrap()).collect()
    }

    #[test]
    fn groups_by_the_set_of_packages() {
        let mut i = Install::new();
        i.package(
            "Downloads/Set/A.package",
            &[
                (TypeId::BHAV, 0x7F00_0001, 0x1000, 1, false),
                (TypeId::STR, 0x7F00_0001, 0x80, 1, false),
                (TypeId::TXTR, 0x7F00_0001, 5, 1, false),
                (TypeId::GMDC, 0x7F00_0001, 6, 1, false),
            ],
        )
        .package(
            "Downloads/Set/B.package",
            &[
                (TypeId::BHAV, 0x7F00_0001, 0x1000, 2, false),
                (TypeId::STR, 0x7F00_0001, 0x80, 2, false),
                (TypeId::TXTR, 0x7F00_0001, 5, 1, false),
                (TypeId::GMDC, 0x7F00_0001, 6, 2, false),
            ],
        )
        .package("Downloads/Other/C.package", &[(TypeId::GMDC, 0x7F00_0001, 6, 3, false)]);
        let (c, groups) = i.plan();
        assert_eq!(c.differing, 3);
        assert_eq!(groups.len(), 2);
        // Behaviour first.
        assert_eq!(names(&groups[0]), ["A.package", "B.package"]);
        assert_eq!(groups[0].folder.as_deref(), Some("Set"));
        assert_eq!(
            groups[0].categories,
            [api::ConflictCategory::Behaviour, api::ConflictCategory::Text]
        );
        assert_eq!(groups[0].keys.len(), 2);
        assert_eq!(names(&groups[1]), ["A.package", "B.package", "C.package"]);
        assert_eq!(groups[1].folder, None);
        assert_eq!(groups[1].categories, [api::ConflictCategory::Visual]);
        assert!(groups.iter().all(|g| g.patch.is_none()));
        let duplicates = c.conflicting().filter(|x| x.2).count();
        assert_eq!(duplicates, 1);
    }

    #[test]
    fn per_package_types_are_not_conflicts() {
        let (nmap, creg, lights) = (TypeId::fourcc(b"NmaP"), TypeId(0xCDB4_67B8), TypeId(0xADEE_8D84));
        let mut i = Install::new();
        i.package(
            "Downloads/A.package",
            &[
                (nmap, 0x5273_7256, 0x1C4A_276C, 1, false),
                (creg, 3, 1, 1, false),
                (creg, 4, 1, 1, false),
                (lights, 0x7FC1_A1F1, 0xFF49_A060, 1, false),
            ],
        )
        .package(
            "Downloads/B.package",
            &[
                (nmap, 0x5273_7256, 0x1C4A_276C, 2, false),
                (creg, 3, 1, 2, false),
                (creg, 4, 1, 2, false),
                (lights, 0x7FC1_A1F1, 0xFF49_A060, 2, false),
            ],
        );
        let (c, groups) = i.plan();
        assert_eq!(c.differing, 2);
        let mut keys = groups[0].keys.clone();
        keys.sort();
        assert_eq!(keys, [(lights.0, 0x7FC1_A1F1, 0xFF49_A060, 0), (creg.0, 4, 1, 0)]);
    }

    fn fix_install(fix_first: bool) -> Install {
        let mut base = own(40, 0x7F00_1234, 0);
        base.push((TypeId::BHAV, 0x7F00_1234, 0x1001, 1, false));
        let fix = vec![(TypeId::BHAV, 0x7F00_1234, 0x1001, 2, false)];
        let mut i = Install::new();
        if fix_first {
            i.package("Downloads/Beds/Cool Bed - Fix.package", &fix)
                .package("Downloads/Beds/Cool Bed.package", &base);
        } else {
            i.package("Downloads/Beds/Cool Bed.package", &base)
                .package("Downloads/Beds/Cool Bed - Fix.package", &fix);
        }
        i
    }

    #[test]
    fn a_named_fix_is_a_patch_that_applies_when_it_loads_last() {
        let (_, groups) = fix_install(false).plan();
        let patch = groups[0].patch.as_ref().expect("a patch");
        assert!(patch.patch.ends_with("Cool Bed - Fix.package"));
        assert!(patch.base.ends_with("Cool Bed.package"));
        assert!(patch.applies);
        assert_eq!(
            patch.signals,
            [
                "smaller than its base",
                "named as a fix",
                "named after its base",
                "mostly its base's resources",
                "in its base's own group",
                "in its base's folder"
            ]
        );

        let (_, groups) = fix_install(true).plan();
        let patch = groups[0].patch.as_ref().expect("a patch");
        assert!(!patch.applies);
    }

    #[test]
    fn applied_patches_sort_after_accidents() {
        let mut i = fix_install(false);
        i.package("Downloads/X.package", &own(1, 0x7F00_9999, 0))
            .package("Downloads/Y.package", &[(TypeId::TXTR, 0x7F00_9999, 0, 9, false)]);
        let (_, groups) = i.plan();
        assert_eq!(groups.len(), 2);
        assert!(groups[0].patch.is_none());
        assert!(groups[1].patch.as_ref().is_some_and(|p| p.applies));
    }

    #[test]
    fn an_unnamed_patch_in_its_base_group() {
        let mut base = own(30, 0x7F00_5555, 0);
        base.push((TypeId::BHAV, 0x7F00_5555, 0x1001, 1, false));
        base.push((TypeId::BHAV, 0x7F00_5555, 0x1002, 1, false));
        let mut i = Install::new();
        i.package("Downloads/Mods/Sofa.package", &base).package(
            "Downloads/Tweaks/Comfier.package",
            &[
                (TypeId::BHAV, 0x7F00_5555, 0x1001, 2, false),
                (TypeId::BHAV, 0x7F00_5555, 0x1002, 2, false),
            ],
        );
        let (_, groups) = i.plan();
        let patch = groups[0].patch.as_ref().expect("a patch");
        assert_eq!(
            patch.signals,
            [
                "smaller than its base",
                "mostly its base's resources",
                "in its base's own group"
            ]
        );
    }

    #[test]
    fn not_patches() {
        // Two variants of a set, the same size.
        let mut i = Install::new();
        let mut a = own(20, 0x7F00_0001, 0);
        a.push((TypeId::GMDC, 0x1C05_32FA, 7, 1, false));
        let mut b = own(20, 0x7F00_0002, 0);
        b.push((TypeId::GMDC, 0x1C05_32FA, 7, 2, false));
        i.package("Downloads/Set/Door.package", &a)
            .package("Downloads/Set/Door Fix.package", &b);
        assert!(i.plan().1[0].patch.is_none());

        // Small, but mostly its own resources and not named as a fix.
        let mut i = Install::new();
        let mut small = own(5, 0x7F00_0003, 0);
        small.push((TypeId::GMDC, 0x1C05_32FA, 7, 2, false));
        let mut big = own(40, 0x7F00_0004, 0);
        big.push((TypeId::GMDC, 0x1C05_32FA, 7, 1, false));
        i.package("Downloads/Big.package", &big)
            .package("Downloads/Small.package", &small);
        assert!(i.plan().1[0].patch.is_none());

        // Two global mods changing the same Maxis tree: the group is the game's.
        let mut i = Install::new();
        let mut big = own(40, 0x7F00_0005, 0);
        big.push((TypeId::BHAV, GAME_GROUP, 0x100, 1, true));
        i.package("Downloads/Big Mod.package", &big).package(
            "Downloads/Small Mod.package",
            &[(TypeId::BHAV, GAME_GROUP, 0x100, 2, true)],
        );
        assert!(i.plan().1[0].patch.is_none());

        // The same file name in two folders: copies of one download.
        let mut i = Install::new();
        let mut big = own(40, 0x1_0000_0001, 0);
        big.push((TypeId::GZPS, 0x1_0000_0001, 99, 1, false));
        let mut small = own(4, 0x1_0000_0001, 0);
        small.push((TypeId::GZPS, 0x1_0000_0001, 99, 2, false));
        i.package("Downloads/A/dress.package", &big)
            .package("Downloads/B/dress.package", &small);
        assert!(i.plan().1[0].patch.is_none());
    }

    /// A copy whose contents couldn't be read is never the one in use, and makes no conflict,
    /// though it loads last: in the copies, the conflicts and the mods views alike.
    #[test]
    fn unreadable_copies_never_win() {
        let mut i = Install::new();
        let (tree, texture) = ((TypeId::BHAV, 0x7F00_0001, 0x1000), (TypeId::TXTR, 0x7F00_0001, 5));
        let entry = |(t, s, n): (TypeId, i64, u32), content| (t, s, n, content, false);
        i.package("Downloads/A.package", &[entry(tree, 1), entry(texture, 1)])
            .package("Downloads/B.package", &[entry(tree, 2), entry(texture, 2)])
            .package("Downloads/C.package", &[entry(texture, 3)]);
        // B's tree and C's texture are unreadable.
        for e in &mut i.entries {
            if (e.package.ends_with("B.package") && e.type_id == TypeId::BHAV) || e.package.ends_with("C.package") {
                e.hash = None;
            }
        }
        let (c, planned) = i.plan();
        let at = |package: &str, t: TypeId| {
            c.entries
                .iter()
                .position(|e| e.package.ends_with(package) && e.type_id == t)
                .unwrap()
        };
        assert_eq!(
            c.winner(&c.entries[at("B.package", TypeId::BHAV)]),
            Some(at("A.package", TypeId::BHAV))
        );
        assert_eq!(
            c.winner(&c.entries[at("C.package", TypeId::TXTR)]),
            Some(at("B.package", TypeId::TXTR))
        );
        // Only the texture is a conflict, between A and B, and B's copy is in use.
        assert_eq!(c.differing, 1);
        assert_eq!(planned.len(), 1);
        assert_eq!(names(&planned[0]), ["A.package", "B.package"]);
        let conflicts: Vec<_> = c.conflicting().collect();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(
            conflicts[0].1,
            [at("B.package", TypeId::TXTR), at("A.package", TypeId::TXTR)]
        );

        let dir = std::env::temp_dir().join(format!("plumb-server-unreadable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("user.db");
        Index::create_if_missing(&db).unwrap();
        let index = Index::open(&db).unwrap();
        let cached = crate::cache::Cached::default();
        cached
            .get_or_try_init(0, || Ok(Copies::new(i.entries.clone(), i.sizes.clone())))
            .unwrap();
        let scan = cached.at(0);
        let found = groups(&index, &scan).unwrap();
        let copies: Vec<&str> = found.groups[0].items[0]
            .copies
            .iter()
            .map(|c| c.package.as_str())
            .collect();
        assert_eq!(copies, ["U:/user/Downloads/B.package", "U:/user/Downloads/A.package"]);

        let mods = crate::mods::mods(&index, &scan).unwrap();
        let row = |name: &str| mods.packages.iter().find(|p| p.path.ends_with(name)).unwrap();
        assert_eq!((row("A.package").conflicts, row("A.package").wins), (1, 0));
        assert_eq!((row("B.package").conflicts, row("B.package").wins), (1, 1));
        assert_eq!((row("C.package").conflicts, row("C.package").wins), (0, 0));
        let b = crate::mods::package(&index, &scan, "U:/user/Downloads/B.package", 10).unwrap();
        assert!(!b.adds[0].wins);
        assert_eq!(b.adds[0].winner.as_deref(), Some("U:/user/Downloads/A.package"));
        assert!(b.conflicts[0].wins);
        let c = crate::mods::package(&index, &scan, "U:/user/Downloads/C.package", 10).unwrap();
        assert!(!c.adds[0].wins);
        assert_eq!(c.adds[0].winner.as_deref(), Some("U:/user/Downloads/B.package"));
        drop(index);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn splits_names_into_words() {
        assert_eq!(words("ld_BrightCASFix"), ["ld", "bright", "cas", "fix"]);
        assert_eq!(words("BabyMod-UPDATE11"), ["baby", "mod", "update", "11"]);
        assert_eq!(words("Fix-for-AL"), ["fix", "for", "al"]);
        assert_eq!(stem("U:/a/Lamp.Bundle.package"), "Lamp");
        assert_eq!(fix_word("prefix"), None);
    }

    #[test]
    fn categories() {
        use api::ConflictCategory::*;
        assert_eq!(category(TypeId::BHAV), Behaviour);
        assert_eq!(category(TypeId(0x9012_468B)), Behaviour);
        assert_eq!(category(TypeId::TXMT), Visual);
        assert_eq!(category(TypeId(0xC9C8_1BAD)), Visual);
        assert_eq!(category(TypeId::TTAS), Text);
        assert_eq!(category(TypeId(0x4E6D_6150)), Other);
        assert!(Behaviour < Visual && Visual < Text && Text < Other);
    }

    #[test]
    fn common_folder() {
        let f = |rels: &[&str]| folder(rels.iter().copied());
        assert_eq!(
            f(&["Downloads/A/B/x.package", "Downloads/A/B/y.package"]).as_deref(),
            Some("A/B")
        );
        assert_eq!(
            f(&["Downloads/A/B/x.package", "Downloads/A/y.package"]).as_deref(),
            Some("A")
        );
        assert_eq!(f(&["Downloads/x.package", "Downloads/A/y.package"]), None);
        assert_eq!(f(&["Downloads/x.package", "Other/y.package"]), None);
        assert_eq!(f(&["Other/x.package", "Other/y.package"]).as_deref(), Some("Other"));
    }
}
