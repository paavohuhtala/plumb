//! The workshop over a fixture game: a TV and its variant in a group with a semi-global, a
//! two-tile table, and a lamp.

use std::cell::Cell;

use plumb_core::Package;

use super::*;
use crate::tree::LOCAL_GROUP;

const TV: u32 = 0x1111_0001;
const VARIANT: u32 = 0x1111_0002;
const TABLE: u32 = 0x2222_0001;
const TABLE_PIECE: u32 = 0x2222_0002;
const LAMP: u32 = 0x3333_0001;
const TV_GROUP: u32 = 0x7F00_0001;
const TABLE_GROUP: u32 = 0x7F00_0002;
const LAMP_GROUP: u32 = 0x7F00_0003;

fn package(files: &[(String, String)]) -> Package {
    let mut tree = SourceTree::default();
    tree.files
        .insert(MANIFEST.into(), b"index = \"long\"\nnames = \"package\"\n".to_vec());
    for (path, text) in files {
        tree.files.insert(path.clone(), text.as_bytes().to_vec());
    }
    let (writer, _) = build(&tree, &BuildOptions::default()).unwrap().package(None).unwrap();
    Package::parse(writer.write().unwrap()).unwrap()
}

fn objd(instance: u32, name: &str, guid: u32, extra: &str) -> String {
    format!(
        "instance = 0x{instance:X}\nname = \"{name}\"\nversion = 0x8C\ntype = \"normal\"\nguid = 0x{guid:08X}\n{extra}"
    )
}

fn files(semiglobal_group: Option<u32>) -> Vec<(String, String)> {
    let mut files: Vec<(&str, String)> = vec![
        (
            "tv/group.toml",
            "group = 0x7F000001\nsemiglobal = \"TestGlobals\"\n".into(),
        ),
        (
            "tv/objd/41A7.toml",
            objd(
                0x41A7,
                "TV",
                TV,
                "interaction_table_id = 0x81\ncatalog_strings_id = 0x7D0\n",
            ),
        ),
        (
            "tv/objd/41A8.toml",
            objd(0x41A8, "TV - Variant", VARIANT, "catalog_strings_id = 0x7D1\n"),
        ),
        ("tv/objf/41A7.toml", "instance = 0x41A7\ninit = 0x1000\n".into()),
        (
            "tv/bhav/1000.sasm",
            "bhav 0x1000 \"Init\" { local[0] = 1 -> true else true }\n".into(),
        ),
        (
            "tv/ttab/81.toml",
            "instance = 0x81\nformat = 0x54\n[[interaction]]\naction = 0x1000\n".into(),
        ),
        ("tv/ttas/81.toml", "instance = 0x81\nen-us = [\"Watch\"]\n".into()),
        (
            "tv/ctss/7D0.toml",
            "instance = 0x7D0\nen-us = [\"Television\", \"A TV\"]\n".into(),
        ),
        (
            "tv/ctss/7D1.toml",
            "instance = 0x7D1\nen-us = [\"TV variant\", \"\"]\n".into(),
        ),
        ("table/group.toml", "group = 0x7F000002\n".into()),
        (
            "table/objd/4200.toml",
            objd(
                0x4200,
                "Table",
                TABLE,
                "multi_tile_master_id = 5\nmulti_tile_sub_index = -1\n",
            ),
        ),
        (
            "table/objd/4201.toml",
            objd(
                0x4201,
                "Table - piece",
                TABLE_PIECE,
                "multi_tile_master_id = 5\nmulti_tile_sub_index = 1\n",
            ),
        ),
        ("lamp/group.toml", "group = 0x7F000003\n".into()),
        (
            "lamp/objd/4300.toml",
            objd(0x4300, "Lamp", LAMP, "catalog_strings_id = 0x7D0\n"),
        ),
        (
            "lamp/ctss/7D0.toml",
            "instance = 0x7D0\nen-us = [\"Desk lamp\", \"\"]\n".into(),
        ),
    ];
    if let Some(group) = semiglobal_group {
        files.push(("globals/group.toml", format!("group = 0x{group:08X}\n")));
        files.push((
            "globals/bhav/2000.sasm",
            "bhav 0x2000 \"Shared\" { local[0] = 1 -> true else true }\n".into(),
        ));
    }
    files.into_iter().map(|(p, t)| (p.to_owned(), t)).collect()
}

/// The game's objects.package, with resources in the TV's semi-global library.
fn game() -> Package {
    let first = package(&files(None));
    let semiglobal = PackageSymbols::new(&first).semiglobal_of(TV_GROUP).unwrap();
    package(&files(Some(semiglobal)))
}

fn titles(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

fn guids_unused() -> impl Fn() -> anyhow::Result<TakenGuids> {
    || panic!("no GUID is chosen")
}

#[test]
fn objects_are_lead_tiles_with_their_names() {
    let game = game();
    let found: Vec<(u32, Vec<String>)> = objects(&game, None).into_iter().map(|o| (o.guid, o.titles)).collect();
    assert_eq!(
        found,
        [
            (TV, titles(&["TV", "Television"])),
            (VARIANT, titles(&["TV - Variant", "TV variant"])),
            (TABLE, titles(&["Table"])),
            (LAMP, titles(&["Lamp", "Desk lamp"])),
        ]
    );
    assert_eq!(objects(&game, Some(TABLE_GROUP)).len(), 1);
}

#[test]
fn lookup_prefers_the_one_exact_match() {
    let game = game();
    let guid = |query: &str, group| find_object(&game, query, group).map(|o| o.guid);
    // "TV" is exact for the TV and partial for its variant.
    assert_eq!(guid("tv", None).unwrap(), TV);
    // Catalog names count.
    assert_eq!(guid("TELEVISION", None).unwrap(), TV);
    assert_eq!(guid("desk", None).unwrap(), LAMP);
    assert_eq!(guid("variant", None).unwrap(), VARIANT);
    // Secondary tiles aren't objects.
    assert!(matches!(guid("piece", None), Err(Error::NoMatch { group: None, .. })));
    // A group narrows the search.
    assert_eq!(guid("a", Some(TABLE_GROUP)).unwrap(), TABLE);
    assert!(matches!(
        guid("tv", Some(LAMP_GROUP)),
        Err(Error::NoMatch {
            group: Some(LAMP_GROUP),
            ..
        })
    ));
    let Err(Error::Ambiguous { matches, .. }) = find_object(&game, "v", None) else {
        panic!("ambiguous")
    };
    assert_eq!(matches.iter().map(|o| o.guid).collect::<Vec<_>>(), [TV, VARIANT]);
}

#[test]
fn objects_of_one_group_are_one_to_extract() {
    let game = game();
    assert_eq!(find_group(&game, "v", None).unwrap().guid, TV);
    let Err(Error::Ambiguous { matches, .. }) = find_group(&game, "a", None) else {
        panic!("ambiguous")
    };
    let groups: Vec<u32> = matches.iter().map(|o| o.group).collect();
    assert_eq!(groups, [TV_GROUP, TABLE_GROUP, LAMP_GROUP]);
}

#[test]
fn an_object_brings_its_group_and_semiglobal() {
    let game = game();
    let symbols = PackageSymbols::new(&game);
    let semiglobal = symbols.semiglobal_of(TV_GROUP).unwrap();
    assert_eq!(object_groups(&symbols, TV_GROUP, true), [TV_GROUP, semiglobal]);
    assert_eq!(object_groups(&symbols, TV_GROUP, false), [TV_GROUP]);
    assert_eq!(object_groups(&symbols, LAMP_GROUP, true), [LAMP_GROUP]);

    let group_files = |tree: &SourceTree| -> Vec<u32> {
        tree.files
            .iter()
            .filter(|(p, _)| p.ends_with(GROUP_FILE))
            .map(|(p, d)| read_group_file(p, d).unwrap().0)
            .collect()
    };
    let extracted = extract(&game, &symbols, "television", None, false).unwrap();
    assert_eq!(extracted.object.guid, TV);
    assert_eq!(extracted.groups, [TV_GROUP]);
    assert_eq!(group_files(&extracted.tree), [TV_GROUP]);
    assert!(Manifest::of(&extracted.tree).unwrap().omit_unchanged);
    assert!(!inherits(&extracted.tree));
    assert!(needs_game(&extracted.tree).unwrap());

    let extracted = extract(&game, &symbols, "tv", None, true).unwrap();
    let mut groups = group_files(&extracted.tree);
    groups.sort();
    assert_eq!(groups, [TV_GROUP, semiglobal]);
    assert!(
        extracted
            .tree
            .files
            .values()
            .any(|d| d.starts_with(b"bhav 0x2000 \"Shared\""))
    );
}

#[test]
fn guids_follow_the_name() {
    let taken = TakenGuids::default();
    let first = taken.derive("Blender", 0, "Blender");
    assert_eq!(first, taken.derive("blender", 0, "x"));
    assert_ne!(first, taken.derive("Blender", 1, "Blender"));
    let mut user = TakenGuids::default();
    // An earlier build of the same clone in user content keeps its GUID; anything else moves.
    user.insert_user(first, "Blender");
    assert_eq!(user.derive("Blender", 0, "Blender"), first);
    assert_ne!(user.derive("Blender", 0, "Other"), first);
    // A GUID under two names, or the game's, is never free.
    user.insert_user(first, "Mixer");
    assert_ne!(user.derive("Blender", 0, "Blender"), first);
    let mut game = TakenGuids::default();
    game.insert_game(first);
    assert_ne!(game.derive("Blender", 0, "Blender"), first);
    game.insert_user(first, "Blender");
    assert!(!game.is_free(first, "Blender"));
}

#[test]
fn clones_take_free_guids() {
    let package = game();
    let symbols = PackageSymbols::new(&package);
    let colours = ColourOptions::default();
    let game = Game {
        package: &package,
        symbols: &symbols,
        colours: &colours,
        sima: None,
    };
    let options = CloneOptions {
        base: Base::Named {
            query: "table",
            group: None,
        },
        name: "Desk",
        description: None,
        guid: None,
        recolors: Recolors::All,
        deep: false,
    };
    let asked = Cell::new(0);
    let free = || {
        asked.set(asked.get() + 1);
        Ok(TakenGuids::default())
    };
    let made = clone(&game, &options, &free).unwrap();
    assert_eq!(asked.get(), 1);
    assert_eq!(made.base_group, TABLE_GROUP);
    let tiles: Vec<(u32, &str)> = made.tiles.iter().map(|t| (t.base.guid, t.name.as_str())).collect();
    assert_eq!(tiles, [(TABLE, "Desk"), (TABLE_PIECE, "Desk - piece")]);
    let derived: Vec<u32> = made.tiles.iter().map(|t| t.guid).collect();
    assert_eq!(derived[0], TakenGuids::default().derive("Desk", 0, "Desk"));

    // Another object in user content has the lead's GUID: the lead moves, the other tile stays.
    let mut taken = TakenGuids::default();
    taken.insert_user(derived[0], "Someone's desk");
    let made = clone(&game, &options, &taken).unwrap();
    assert_ne!(made.tiles[0].guid, derived[0]);
    assert!(taken.is_free(made.tiles[0].guid, "Desk"));
    assert_eq!(made.tiles[1].guid, derived[1]);
    // An earlier build of the same clone keeps it.
    let mut earlier = TakenGuids::default();
    earlier.insert_user(derived[0], "Desk");
    assert_eq!(clone(&game, &options, &earlier).unwrap().tiles[0].guid, derived[0]);

    // A GUID asked for must be free, and no game object's.
    for guid in [derived[0], VARIANT] {
        let options = CloneOptions {
            guid: Some(guid),
            ..options
        };
        assert!(matches!(clone(&game, &options, &taken), Err(Error::GuidTaken(g)) if g == guid));
    }
    let options = CloneOptions {
        base: Base::Guid(0xDEAD_BEEF),
        ..options
    };
    assert!(matches!(
        clone(&game, &options, &taken),
        Err(Error::NotAGameObject(0xDEAD_BEEF))
    ));
}

#[test]
fn forks_and_reverts_parts_of_a_clone() {
    let package = game();
    let symbols = PackageSymbols::new(&package);
    let colours = ColourOptions::default();
    let game = Game {
        package: &package,
        symbols: &symbols,
        colours: &colours,
        sima: None,
    };
    let options = CloneOptions {
        base: Base::Guid(TV),
        name: "Retro TV",
        description: None,
        guid: None,
        recolors: Recolors::All,
        deep: false,
    };
    let made = clone(&game, &options, &TakenGuids::default()).unwrap();
    let folder = made.cloned.folder.clone();
    let mut tree = made.cloned.tree;

    // The clone has its name, so forking chooses no GUID.
    let forked = fork(&game, &tree, &folder, &["TTAB/81".to_owned()], false, &guids_unused()).unwrap();
    let ttab = ResourceKey::new(TypeId::TTAB, LOCAL_GROUP, 0x81, 0);
    assert!(forked.keys.contains(&ttab));
    let sidecar = forked.files.keys().find(|p| p.ends_with(".meta")).unwrap().clone();
    let path = sidecar.strip_suffix(".meta").unwrap().to_owned();
    assert_eq!(forked.files.len(), 2);
    assert!(forked.files.contains_key(&path));
    tree.files.extend(forked.files);
    assert!(matches!(
        fork(&game, &tree, &folder, &["TTAB/81".to_owned()], false, &guids_unused()),
        Err(Error::Source(_))
    ));

    let objd = tree.files.keys().find(|p| p.contains("/objd/")).unwrap().clone();
    assert!(matches!(
        revert(&game, &tree, RevertTarget::File(&objd)),
        Err(Error::CarriesGuid(_))
    ));
    let reverted = revert(
        &game,
        &tree,
        RevertTarget::Part {
            folder: &folder,
            part: "TTAB/81",
        },
    )
    .unwrap();
    assert_eq!(reverted.reverted, std::slice::from_ref(&path));
    assert_eq!(reverted.delete, [path.clone(), sidecar]);
    assert_eq!(revert(&game, &tree, RevertTarget::File(&path)).unwrap(), reverted);

    // Forking everything leaves nothing to fork.
    let all = fork(&game, &tree, &folder, &[], true, &guids_unused()).unwrap();
    assert!(!all.files.is_empty());
    tree.files.extend(all.files);
    let none = fork(&game, &tree, &folder, &[], true, &guids_unused()).unwrap();
    assert!(none.keys.is_empty() && none.files.is_empty());
}

#[test]
fn reverts_an_override_to_the_game() {
    let package = game();
    let symbols = PackageSymbols::new(&package);
    let colours = ColourOptions::default();
    let game = Game {
        package: &package,
        symbols: &symbols,
        colours: &colours,
        sima: None,
    };
    let mut tree = extract(&package, &symbols, "lamp", None, false).unwrap().tree;
    let objd = tree.files.keys().find(|p| p.contains("/objd/")).unwrap().clone();
    let folder = group_folder_of(&tree, &objd).unwrap();
    let reverted = revert(
        &game,
        &tree,
        RevertTarget::Part {
            folder: &folder,
            part: "OBJD/4300",
        },
    )
    .unwrap();
    assert_eq!(reverted.delete, std::slice::from_ref(&objd));
    assert!(matches!(
        revert(
            &game,
            &tree,
            RevertTarget::Part {
                folder: &folder,
                part: "lamp"
            }
        ),
        Err(Error::NotAPart(_))
    ));

    // A resource the game doesn't have isn't an override.
    let new = format!("{folder}bcon/0100.toml");
    tree.files
        .insert(new.clone(), b"instance = 0x100\nvalues = [{ value = 1 }]\n".to_vec());
    assert!(matches!(
        revert(&game, &tree, RevertTarget::File(&new)),
        Err(Error::NotAnOverride { .. })
    ));
    assert!(matches!(
        revert(&game, &tree, RevertTarget::File("package.toml")),
        Err(Error::NotInGroupFolder(_))
    ));
}

#[test]
fn forks_game_resources_by_full_key_into_overrides() {
    let package = game();
    let symbols = PackageSymbols::new(&package);
    let colours = ColourOptions::default();
    let game = Game {
        package: &package,
        symbols: &symbols,
        colours: &colours,
        sima: None,
    };
    let library = symbols.semiglobal_of(TV_GROUP).unwrap();
    let shared = ResourceKey::new(TypeId::BHAV, library, 0x2000, 0);
    let ttab = ResourceKey::new(TypeId::TTAB, TV_GROUP, 0x81, 0);

    // An empty tree gets a manifest, the library's folder and the fork.
    let mut tree = SourceTree::default();
    let forked = fork_keys(&game, &tree, &[shared]).unwrap();
    assert_eq!(forked.keys, [shared]);
    assert!(forked.files.contains_key(MANIFEST));
    let group_file = forked.files.keys().find(|p| p.ends_with("group.toml")).unwrap().clone();
    let text = String::from_utf8(forked.files[&group_file].clone()).unwrap();
    assert!(text.contains(&format!("[inherit]\ngroup = 0x{library:08X}")), "{text}");
    let sasm = forked.files.keys().find(|p| p.ends_with(".sasm")).unwrap().clone();
    assert!(forked.files.contains_key(&format!("{sasm}.meta")));
    assert_eq!(forked.files.len(), 4);
    tree.files.extend(forked.files);

    // Unchanged, the tree builds nothing; edited, it builds the one tree.
    let packaged = |tree: &SourceTree| -> Vec<ResourceKey> {
        let built = build(tree, &game.build_options(true)).unwrap_or_else(|e| panic!("{e}"));
        let (writer, _) = built.package(Some(&symbols)).unwrap();
        let package = Package::parse(writer.write().unwrap()).unwrap();
        package
            .entries
            .iter()
            .map(|e| e.key)
            .filter(|k| k.type_id != TypeId::DIR)
            .collect()
    };
    assert!(packaged(&tree).is_empty());
    let text = String::from_utf8(tree.files[&sasm].clone()).unwrap();
    tree.files
        .insert(sasm.clone(), text.replace("local[0] = 1", "local[0] = 2").into_bytes());
    assert_eq!(packaged(&tree), [shared]);

    // The same group's folder is found again; another group gets its own, naming the lead.
    let again = fork_keys(&game, &tree, &[ttab]).unwrap();
    assert!(again.files.keys().filter(|p| p.ends_with("group.toml")).count() == 1);
    let tv_group = again.files.keys().find(|p| p.ends_with("group.toml")).unwrap();
    assert_ne!(*tv_group, group_file);
    assert!(String::from_utf8_lossy(&again.files[tv_group]).contains(&format!("object = 0x{TV:08X}")));
    assert!(!again.files.contains_key(MANIFEST));
    let both = fork_keys(&game, &tree, &[ttab, shared]);
    assert!(both.unwrap_err().to_string().contains("forked already"));

    // What the game doesn't have, and a folder that holds the group without inheriting.
    let missing = ResourceKey::new(TypeId::BHAV, library, 0x2001, 0);
    assert!(matches!(
        fork_keys(&game, &tree, &[missing]),
        Err(Error::NotInTheGame(k)) if k == missing
    ));
    let extracted = extract(&package, &symbols, "lamp", None, false).unwrap().tree;
    let objd = ResourceKey::new(TypeId::OBJD, LAMP_GROUP, 0x4300, 0);
    assert!(matches!(
        fork_keys(&game, &extracted, &[objd]),
        Err(Error::NotInheriting { group: LAMP_GROUP, .. })
    ));
}
