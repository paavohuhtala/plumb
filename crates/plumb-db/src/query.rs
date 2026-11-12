//! Queries over an index: the copies of a key, its pack history, and corpus measurements.

use std::cmp::{Ordering, Reverse};

use anyhow::{Result, anyhow, bail};
use plumb_core::TypeId;
use rusqlite::{OptionalExtension, params};

use crate::index::{Index, local_scope};
use crate::provenance::{Confidence, Provenance, Templates, classify_user_game_data};
use crate::scan::{Role, is_user_game_data};

/// A key to look up: `BHAV/7FD46CD0/2042`, optionally with a resource word
/// (`…/2042/1C050000`), `plumb:` in front, and `local:<file stem>` for the group of a package's
/// local resources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyQuery {
    pub type_id: TypeId,
    pub group: GroupQuery,
    pub instance: u32,
    /// Every resource word if `None`.
    pub resource: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupQuery {
    Group(u32),
    /// The local group of packages with this lower-cased file stem.
    Local(String),
}

impl std::str::FromStr for KeyQuery {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        let parts: Vec<&str> = s.strip_prefix("plumb:").unwrap_or(s).split('/').collect();
        let hex = |t: &str| u32::from_str_radix(t.trim_start_matches("0x"), 16).map_err(|_| anyhow!("{t} is not hex"));
        let (type_token, group, instance, resource) = match parts.as_slice() {
            [t, g, i] => (*t, *g, hex(i)?, None),
            [t, g, i, r] => (*t, *g, hex(i)?, Some(hex(r)?)),
            _ => bail!("{s}: expected TYPE/GROUP/INSTANCE[/RESOURCE]"),
        };
        let Some(type_id) = TypeId::from_name(type_token) else {
            bail!("{type_token} is not a type name, FourCC or hex ID");
        };
        let group = match group.strip_prefix("local:") {
            Some(stem) => GroupQuery::Local(stem.to_ascii_lowercase()),
            None => GroupQuery::Group(hex(group)?),
        };
        Ok(Self {
            type_id,
            group,
            instance,
            resource,
        })
    }
}

impl KeyQuery {
    /// The group as entries store it: local groups by their scope.
    pub fn scope(&self) -> i64 {
        match &self.group {
            GroupQuery::Group(g) => i64::from(*g),
            GroupQuery::Local(stem) => local_scope(stem),
        }
    }
}

/// A group as key URIs write it: `7FD46CD0`, or `local:<file stem>`.
impl std::fmt::Display for GroupQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GroupQuery::Group(g) => write!(f, "{g:08X}"),
            GroupQuery::Local(stem) => write!(f, "local:{stem}"),
        }
    }
}

/// The key URI: `plumb:BHAV/7FD46CD0/2042`, with the resource word if there is one.
impl std::fmt::Display for KeyQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "plumb:{}/{}", self.type_id.name(), self.group)?;
        write!(f, "/{:X}", self.instance)?;
        match self.resource {
            Some(r) => write!(f, "/{r:08X}"),
            None => Ok(()),
        }
    }
}

/// Which index a copy comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    Game,
    User,
}

/// One package's copy of a key.
#[derive(Debug, Clone)]
pub struct Copy {
    pub layer: Layer,
    pub path: String,
    pub pack: String,
    pub pack_order: usize,
    /// The path under the pack's `TSData`.
    pub rel: String,
    pub role: Role,
    pub position: Option<usize>,
    pub resource: u32,
    /// The entry's place in the package's index; a package's first entry for a key wins.
    pub idx: u32,
    pub hash: Option<[u8; 16]>,
}

/// How a user-content index's live packages relate to the game and to each other, counted per
/// package and key.
#[derive(Debug, Clone, Default)]
pub struct OverrideSummary {
    /// Copies of a key the game has too.
    pub overrides: usize,
    /// Of those, the ones identical to the game's winning copy.
    pub identical: usize,
    /// Keys more than one package has, but the ones the game reads per package.
    pub shared: usize,
    /// Of those, the ones whose copies differ: the load order decides which one the game uses.
    pub conflicting: usize,
}

/// The size of an index.
#[derive(Debug, Clone, Default)]
pub struct Totals {
    pub entries: usize,
    /// Distinct contents.
    pub contents: usize,
    /// Packages by role.
    pub packages: Vec<(String, usize)>,
}

/// A package of an index.
#[derive(Debug, Clone)]
pub struct PackageRow {
    pub layer: Layer,
    pub path: String,
    pub pack: String,
    pub pack_order: usize,
    pub rel: String,
    pub role: Role,
    pub position: Option<usize>,
    pub size: u64,
    /// The file's modification time, in seconds since the Unix epoch.
    pub mtime: i64,
    /// The DBPF header's created-date field: 0 in Maxis packages, set by some tools.
    pub created: Option<u32>,
    /// Where a game package comes from, or a user package in the game's own folders of the
    /// user-data root ([`USER_GAME_DATA`](crate::scan::USER_GAME_DATA)); `None` for other user content.
    pub provenance: Option<Provenance>,
    pub confidence: Option<Confidence>,
    /// The signals behind the provenance (`known_mod:cep`, `sibling_mismatch`, `date_outlier`,
    /// `maxis_path`, `name_pattern`, `writer_created_date`).
    pub evidence: Vec<String>,
    pub entries: usize,
    /// Why it couldn't be read.
    pub error: Option<String>,
}

/// An entry of a package.
#[derive(Debug, Clone)]
pub struct EntryRow {
    pub idx: u32,
    pub type_id: TypeId,
    pub group: u32,
    pub instance: u32,
    pub resource: u32,
    /// For a local-group resource the game moves to its file's group, the file stem it is keyed
    /// by.
    pub local: Option<String>,
    /// The size in the package, compressed or not.
    pub stored: u32,
    /// The decompressed size; `None` if the contents can't be read.
    pub size: Option<u32>,
    pub hash: Option<[u8; 16]>,
}

impl EntryRow {
    pub fn key(&self) -> KeyQuery {
        KeyQuery {
            type_id: self.type_id,
            group: match &self.local {
                Some(stem) => GroupQuery::Local(stem.clone()),
                None => GroupQuery::Group(self.group),
            },
            instance: self.instance,
            resource: (self.resource != 0).then_some(self.resource),
        }
    }
}

/// A run of packs whose copies of a file hold the same contents for a key; `hash` is `None`
/// where the key is missing from their copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub packs: Vec<String>,
    pub hash: Option<[u8; 16]>,
}

impl Index {
    /// Every copy of `key` in the index and the game index attached beneath it: live ones in
    /// registration order, topmost first, with the copies that can't be read after the readable
    /// ones, since they never win; then the others by pack. The first copy of each resource word
    /// is its winner, if it is live and readable.
    pub fn copies(&self, key: &KeyQuery) -> Result<Vec<Copy>> {
        let mut copies = self.copies_in("main", Layer::User, key)?;
        if self.game {
            copies.extend(self.copies_in("game", Layer::Game, key)?);
        } else {
            copies.iter_mut().for_each(|c| c.layer = Layer::Game);
        }
        copies.sort_by(|a, b| {
            // A package's first entry for a key wins.
            let live = |c: &Copy| c.position.map(|p| (c.hash.is_none(), Reverse((c.layer, p)), c.idx));
            match (live(a), live(b)) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => (a.pack_order, &a.rel, a.idx).cmp(&(b.pack_order, &b.rel, b.idx)),
            }
        });
        Ok(copies)
    }

    fn copies_in(&self, schema: &str, layer: Layer, key: &KeyQuery) -> Result<Vec<Copy>> {
        let scope: i64 = match &key.group {
            GroupQuery::Group(g) => i64::from(*g),
            GroupQuery::Local(stem) => local_scope(stem),
        };
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT p.path, p.pack, p.pack_order, p.rel, p.role, p.position, e.resource, e.idx, e.hash
             FROM {schema}.entry e JOIN {schema}.package p ON p.id = e.package
             WHERE e.type = ?1 AND e.scope = ?2 AND e.instance = ?3 AND (?4 IS NULL OR e.resource = ?4)"
        ))?;
        let rows = stmt.query_map(params![key.type_id.0, scope, key.instance, key.resource], |r| {
            Ok(Copy {
                layer,
                path: r.get(0)?,
                pack: r.get(1)?,
                pack_order: r.get(2)?,
                rel: r.get(3)?,
                role: Role::parse(&r.get::<_, String>(4)?).unwrap_or(Role::Live),
                position: r.get(5)?,
                resource: r.get(6)?,
                idx: r.get(7)?,
                hash: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How this user-content index's live packages override the attached game index and each
    /// other.
    pub fn override_summary(&self) -> Result<OverrideSummary> {
        if !self.game {
            bail!("no game index attached");
        }
        let (overrides, identical): (usize, Option<usize>) = self.conn.query_row(
            "WITH u AS (
                 SELECT DISTINCT e.package, e.type, e.scope, e.instance, e.resource, e.hash
                 FROM main.package p CROSS JOIN main.entry e ON e.package = p.id WHERE p.role = 'live')
             SELECT COUNT(*), SUM(u.hash = g.hash) FROM u JOIN game.live_winner g ON g.type = u.type
                 AND g.scope = u.scope AND g.instance = u.instance AND g.resource = u.resource",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let (shared, conflicting): (usize, Option<usize>) = self.conn.query_row(
            &format!(
                "SELECT COUNT(*), SUM(contents > 1) FROM (
                     SELECT COUNT(DISTINCT e.package) AS packages, COUNT(DISTINCT e.hash) AS contents
                     FROM main.entry e JOIN main.package p ON p.id = e.package
                     WHERE p.role = 'live' AND NOT {}
                     GROUP BY e.type, e.scope, e.instance, e.resource HAVING packages > 1)",
                crate::mods::read_per_package_sql()
            ),
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(OverrideSummary {
            overrides,
            identical: identical.unwrap_or(0),
            shared,
            conflicting: conflicting.unwrap_or(0),
        })
    }

    /// Every package of the index and the game index attached beneath it, the game's first,
    /// each in pack order and then by path.
    pub fn packages(&self) -> Result<Vec<PackageRow>> {
        let mut out = Vec::new();
        let schemas: &[(&str, Layer)] = if self.game {
            &[("game", Layer::Game), ("main", Layer::User)]
        } else {
            &[("main", Layer::Game)]
        };
        for &(schema, layer) in schemas {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT p.path, p.pack, p.pack_order, p.rel, p.role, p.position, p.size, p.error, p.entries,
                        p.mtime_ns / 1000000000, p.created, p.provenance, p.confidence, p.evidence, p.file_hash
                 FROM {schema}.package p
                 ORDER BY p.pack_order, p.rel"
            ))?;
            let rows = stmt.query_map([], |r| {
                let row = PackageRow {
                    layer,
                    path: r.get(0)?,
                    pack: r.get(1)?,
                    pack_order: r.get(2)?,
                    rel: r.get(3)?,
                    role: Role::parse(&r.get::<_, String>(4)?).unwrap_or(Role::Live),
                    position: r.get(5)?,
                    size: r.get(6)?,
                    error: r.get(7)?,
                    entries: r.get(8)?,
                    mtime: r.get(9)?,
                    created: r.get(10)?,
                    provenance: r.get::<_, Option<String>>(11)?.as_deref().and_then(Provenance::parse),
                    confidence: r.get::<_, Option<String>>(12)?.as_deref().and_then(Confidence::parse),
                    evidence: r
                        .get::<_, Option<String>>(13)?
                        .unwrap_or_default()
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect(),
                };
                Ok((row, r.get::<_, Option<[u8; 16]>>(14)?))
            })?;
            let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
            let templates = if layer == Layer::User && rows.iter().any(|(p, _)| is_user_game_data(&p.rel)) {
                self.user_game_data_templates()?
            } else {
                Templates::default()
            };
            out.extend(rows.into_iter().map(|(mut p, hash)| {
                if layer == Layer::User && is_user_game_data(&p.rel) {
                    let v = classify_user_game_data(&p.rel, hash, &templates);
                    p.provenance = Some(v.provenance);
                    p.confidence = Some(v.confidence);
                    p.evidence = v.evidence;
                }
                p
            }));
        }
        Ok(out)
    }

    /// The game index's templates for the user-data root's game folders.
    fn user_game_data_templates(&self) -> Result<Templates> {
        let mut out = Templates::default();
        let mut stmt = self.conn.prepare_cached(
            "SELECT rel, file_hash FROM game.package WHERE role = 'template' AND rel LIKE 'Res/UserData/%'",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<[u8; 16]>>(1)?)))?;
        for row in rows {
            let (rel, hash) = row?;
            let Some(under) = rel.get("Res/UserData/".len()..) else {
                continue;
            };
            if !is_user_game_data(under) {
                continue;
            }
            out.paths.insert(under.to_ascii_lowercase());
            if let Some(hash) = hash {
                out.hashes.insert(hash);
            }
        }
        Ok(out)
    }

    /// The entries of the package at `path` in index order from `offset`, at most `limit`, and
    /// how many it has in all; `None` if no index has the package.
    pub fn entries(&self, path: &str, offset: usize, limit: usize) -> Result<Option<(usize, Vec<EntryRow>)>> {
        let schemas: &[&str] = if self.game { &["main", "game"] } else { &["main"] };
        for schema in schemas {
            let package: Option<(i64, usize)> = self
                .conn
                .prepare_cached(&format!("SELECT id, entries FROM {schema}.package WHERE path = ?1"))?
                .query_row([path], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            let Some((package, total)) = package else { continue };
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT e.idx, e.type, e.grp, e.instance, e.resource, l.stem, e.stored, e.size, e.hash
                 FROM {schema}.entry e LEFT JOIN {schema}.local_group l ON l.scope = e.scope
                 WHERE e.package = ?1 ORDER BY e.idx LIMIT ?2 OFFSET ?3"
            ))?;
            let rows = stmt.query_map(params![package, limit, offset], |r| {
                Ok(EntryRow {
                    idx: r.get(0)?,
                    type_id: TypeId(r.get(1)?),
                    group: r.get(2)?,
                    instance: r.get(3)?,
                    resource: r.get(4)?,
                    local: r.get(5)?,
                    stored: r.get(6)?,
                    size: r.get(7)?,
                    hash: r.get(8)?,
                })
            })?;
            return Ok(Some((total, rows.collect::<rusqlite::Result<_>>()?)));
        }
        Ok(None)
    }

    /// The packs with a copy of the file at `rel` (`Res/Objects/objects.package`) in the game
    /// index, in pack order.
    pub fn packs_with(&self, rel: &str) -> Result<Vec<String>> {
        let schema = if self.game { "game" } else { "main" };
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT pack FROM {schema}.package WHERE rel = ?1 ORDER BY pack_order"
        ))?;
        let rows = stmt.query_map([rel], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn totals(&self) -> Result<Totals> {
        let count = |sql: &str| self.conn.query_row(sql, [], |r| r.get::<_, usize>(0));
        let mut stmt = self
            .conn
            .prepare("SELECT role, COUNT(*) FROM package GROUP BY role ORDER BY role")?;
        let roles = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(Totals {
            entries: count("SELECT COALESCE(SUM(entries), 0) FROM main.package")?,
            contents: count("SELECT COUNT(*) FROM content")?,
            packages: roles.collect::<rusqlite::Result<_>>()?,
        })
    }
}

/// The history of one key in the file at `rel`, given its copies and the packs with a copy of
/// the file: consecutive packs with the same contents are one version.
pub fn history(copies: &[Copy], rel: &str, resource: u32, packs: &[String]) -> Vec<Version> {
    let mut versions: Vec<Version> = Vec::new();
    for pack in packs {
        let hash = copies
            .iter()
            .filter(|c| c.rel == rel && c.resource == resource && &c.pack == pack)
            .min_by_key(|c| c.idx)
            .and_then(|c| c.hash);
        match versions.last_mut() {
            Some(v) if v.hash == hash => v.packs.push(pack.clone()),
            _ => versions.push(Version {
                packs: vec![pack.clone()],
                hash,
            }),
        }
    }
    versions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keys() {
        let k: KeyQuery = "plumb:BHAV/7FD46CD0/2042".parse().unwrap();
        assert_eq!(
            k,
            KeyQuery {
                type_id: TypeId::BHAV,
                group: GroupQuery::Group(0x7FD4_6CD0),
                instance: 0x2042,
                resource: None
            }
        );
        let k: KeyQuery = "4C697E5A/local:Foo/1/1C050000".parse().unwrap();
        assert_eq!(
            (k.type_id, k.group, k.resource),
            (TypeId::MMAT, GroupQuery::Local("foo".into()), Some(0x1C05_0000))
        );
        let k: KeyQuery = "plumb:9012468B/FFFFFFFF/FF0012AB".parse().unwrap();
        assert_eq!(
            (k.type_id, k.to_string()),
            (TypeId::OLUA, "plumb:OLUA/FFFFFFFF/FF0012AB".to_owned())
        );
        assert!("BHAV/1".parse::<KeyQuery>().is_err());
        for uri in [
            "plumb:BHAV/7FD46CD0/2042",
            "plumb:MMAT/local:foo/1/1C050000",
            "plumb:OLUA/FFFFFFFF/FF0012AB",
            "plumb:GLUA/FFFFFFFF/FF0012AC",
            "plumb:00000001/00000001/0",
        ] {
            assert_eq!(uri.parse::<KeyQuery>().unwrap().to_string(), uri);
        }
    }

    /// A package in the user folder's pet and collection folders is Maxis's when it is a template
    /// of the install byte for byte, rewritten by the game at a template's path, and otherwise the
    /// player's; other user packages have no provenance.
    #[test]
    fn user_game_data_by_templates() {
        use crate::scan::{Found, USER_PACK};
        use crate::testing::{key, package, scratch, strings};
        let dir = scratch("user-game-data");
        let table = |text: &str| vec![(key(TypeId::STR, 0x7F00_0001, 1), strings(&[(1, text)]))];
        let template = dir.join("game/Res/UserData/PetBreeds/0x1_Collie.package");
        package(&template, &table("collie"));
        let husky = dir.join("game/Res/UserData/PetBreeds/0x2_Husky.package");
        package(&husky, &table("husky"));
        let found =
            |path: std::path::PathBuf, rel: &str, pack: &'static str, role: Role, position: Option<usize>| Found {
                path,
                pack,
                pack_order: if pack == USER_PACK { 1000 } else { 0 },
                rel: rel.to_owned(),
                role,
                position,
            };
        let game_db = dir.join("game.db");
        let mut game = Index::open_writer(&game_db).unwrap();
        let shipped = found(
            template.clone(),
            "Res/UserData/PetBreeds/0x1_Collie.package",
            "Base",
            Role::Template,
            None,
        );
        let husky = found(
            husky,
            "Res/UserData/PetBreeds/0x2_Husky.package",
            "Base",
            Role::Template,
            None,
        );
        game.update(&[shipped, husky]).unwrap();

        let user_dir = dir.join("user");
        let same = user_dir.join("PetBreeds/0x1_Collie.package");
        std::fs::create_dir_all(same.parent().unwrap()).unwrap();
        std::fs::copy(&template, &same).unwrap();
        let rewritten = user_dir.join("PetBreeds/0x2_husky.package");
        let own = user_dir.join("Collections/CustomCollections.package");
        let downloaded = user_dir.join("Downloads/mod.package");
        package(&rewritten, &table("husky, played"));
        package(&own, &table("mine"));
        package(&downloaded, &table("mod"));
        let user_db = dir.join("user.db");
        let mut user = Index::open_writer(&user_db).unwrap();
        user.attach_game(&game_db).unwrap();
        let rows = [
            (same, "PetBreeds/0x1_Collie.package"),
            (rewritten, "PetBreeds/0x2_husky.package"),
            (own, "Collections/CustomCollections.package"),
            (downloaded, "Downloads/mod.package"),
        ];
        let founds: Vec<Found> = rows
            .iter()
            .enumerate()
            .map(|(i, (path, rel))| found(path.clone(), rel, USER_PACK, Role::Live, Some(i)))
            .collect();
        user.update(&founds).unwrap();
        drop((game, user));

        let reader = crate::IndexPaths {
            game: game_db,
            user: Some(user_db),
        }
        .open()
        .unwrap();
        let verdicts: Vec<_> = reader
            .packages()
            .unwrap()
            .into_iter()
            .filter(|p| p.layer == Layer::User)
            .map(|p| (p.rel, p.provenance, p.evidence))
            .collect();
        let expect = |rel: &str, provenance: Option<Provenance>, evidence: &[&str]| {
            (
                rel.to_owned(),
                provenance,
                evidence.iter().map(|e| (*e).to_owned()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            verdicts,
            [
                expect(
                    "Collections/CustomCollections.package",
                    Some(Provenance::Added),
                    &["no_template"]
                ),
                expect("Downloads/mod.package", None, &[]),
                expect(
                    "PetBreeds/0x1_Collie.package",
                    Some(Provenance::Maxis),
                    &["template_match"]
                ),
                expect(
                    "PetBreeds/0x2_husky.package",
                    Some(Provenance::MaxisReplaced),
                    &["template_changed"]
                ),
            ]
        );
        drop(reader);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
