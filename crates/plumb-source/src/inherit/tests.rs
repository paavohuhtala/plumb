//! Clones and overrides over a fixture game: an object group with a variant, and a package of
//! colour options.

use plumb_core::Package;

use super::*;
use crate::build::{BuildOptions, build};
use crate::unpack::{UnpackOptions, unpack};

const TV: u32 = 0x1111_0001;
const VARIANT: u32 = 0x1111_0002;
const CLONE: u32 = 0xAAAA_0001;
const TV_GROUP: u32 = 0x7F00_0001;
const FAMILY: &str = "1fd4ecb6-8394-4d5d-a7b3-9a4c6614d242";

fn package(files: &[(&str, &str)]) -> Package {
    let mut tree = SourceTree::default();
    tree.files
        .insert(MANIFEST.into(), b"index = \"long\"\nnames = \"package\"\n".to_vec());
    for (path, text) in files {
        tree.files.insert((*path).to_owned(), text.as_bytes().to_vec());
    }
    let (writer, _) = crate::build(&tree, &BuildOptions::default())
        .unwrap()
        .package(None)
        .unwrap();
    Package::parse(writer.write().unwrap()).unwrap()
}

/// The game's objects.package: a TV with a variant in its group.
fn game() -> Package {
    package(&game_files())
}

/// The files of [`game`], for a game that differs in some.
fn game_files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("o/group.toml", "group = 0x7F000001\nsemiglobal = \"TestGlobals\"\n"),
        (
            "o/objd/41A7.toml",
            "instance = 0x41A7\nname = \"TV\"\nversion = 0x8C\ntype = \"normal\"\nguid = 0x11110001\n\
             interaction_table_id = 0x81\ncatalog_strings_id = 0x7D0\nprice = 300\nname_reference = \"tv\"\n",
        ),
        (
            "o/objd/41A8.toml",
            "instance = 0x41A8\nname = \"TV - Variant\"\nversion = 0x8C\ntype = \"normal\"\nguid = 0x11110002\n\
             catalog_strings_id = 0x7D1\nname_reference = \"tv_variant\"\n",
        ),
        ("o/objf/41A7.toml", "instance = 0x41A7\ninit = 0x1000\n"),
        ("o/objf/41A8.toml", "instance = 0x41A8\ninit = 0x1000\n"),
        (
            "o/bhav/1000.sasm",
            "bhav 0x1000 \"Init\" { call private \"Main\" () -> true else true }\n",
        ),
        (
            "o/bhav/1001.sasm",
            "bhav 0x1001 \"Main\" { set_to_next(search: object_of_type, guid: 0x11110001) -> true else true }\n",
        ),
        (
            "o/bcon/1000.toml",
            "instance = 0x1000\nvalues = [{ value = 4, label = \"b\" }]\n",
        ),
        (
            "o/ttab/81.toml",
            "instance = 0x81\nformat = 0x54\n[[interaction]]\naction = 0x1000\n",
        ),
        ("o/ttas/81.toml", "instance = 0x81\nen-us = [\"Watch\"]\n"),
        (
            "o/str/85.toml",
            "instance = 0x85\nen-us = [\"\", \"tvModel\"]\nfr = [\"\", \"tvModele\"]\n",
        ),
        (
            "o/ctss/7D0.toml",
            "instance = 0x7D0\nen-us = [\"TV\", \"A TV\"]\nfr = [\"Tele\", \"Une tele\"]\n",
        ),
        ("o/ctss/7D1.toml", "instance = 0x7D1\nen-us = [\"TV variant\", \"\"]\n"),
    ]
}

/// The global group, of which an override forks a tree.
const GLOBAL_GROUP: u32 = 0x7FD4_6CD0;

/// [`game`] with a global group of one tree.
fn game_with_globals() -> Package {
    let mut files = game_files();
    files.push(("g/group.toml", "group = 0x7FD46CD0\n"));
    files.push((
        "g/bhav/0100.sasm",
        "bhav 0x0100 \"Helper\" { set_to_next(search: object_of_type, guid: 0x11110001) -> true else true }\n",
    ));
    package(&files)
}

fn mmat(instance: u32, guid: u32, default: bool, name: &str) -> String {
    format!(
        "instance = 0x{instance:X}\n[properties]\nname = \"{name}\"\nobjectGUID = 0x{guid:08X}\n\
         family = \"{FAMILY}\"\ndefaultMaterial = {default}\nsubsetName = \"screen\"\n"
    )
}

/// The game's colour options: two for the TV, one for its variant.
fn materials() -> Package {
    let red = mmat(0x5000, TV, true, "tv_red");
    let blue = mmat(0x5001, TV, false, "tv_blue");
    let variant = mmat(0x5002, VARIANT, true, "variant_red");
    package(&[
        ("m/group.toml", "group = 0x1C050000\n"),
        ("m/mmat/5000.toml", &red),
        ("m/mmat/5001.toml", &blue),
        ("m/mmat/5002.toml", &variant),
    ])
}

struct Fixture {
    game: Package,
    materials: Package,
}

impl Fixture {
    fn new() -> Self {
        Self {
            game: game(),
            materials: materials(),
        }
    }

    fn colours(&self) -> ColourOptions {
        let mut colours = ColourOptions::default();
        assert_eq!(colours.add(&self.materials), 3);
        colours
    }
}

fn spec(guids: &[u32], deep: bool) -> CloneSpec<'_> {
    CloneSpec {
        base: TV,
        name: "Retro TV",
        description: Some("An old TV"),
        guids,
        recolors: Recolors::All,
        deep,
        from: None,
        index: IndexFormat::Long,
    }
}

type Contents = BTreeMap<ResourceKey, Vec<u8>>;

fn built(tree: &SourceTree, game: &PackageSymbols, colours: Option<&ColourOptions>) -> Contents {
    let built = build(
        tree,
        &BuildOptions {
            base: Some(game),
            sima: None,
            colours,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    built.resources.into_iter().map(|(k, d)| (k, d.into_owned())).collect()
}

/// Name tables by their US English strings, as source trees store them.
fn english(resources: &Contents) -> Contents {
    resources
        .iter()
        .map(|(k, d)| (*k, english_only(k, d, true).unwrap_or_else(|| d.clone())))
        .collect()
}

fn local(type_id: TypeId, instance: u32) -> ResourceKey {
    ResourceKey::new(type_id, LOCAL_GROUP, instance, 0)
}

/// Forks everything `cloned` still inherits.
fn fork_all(tree: &mut SourceTree, folder: &str, game: &PackageSymbols, colours: &ColourOptions) {
    let f = open_folder(tree, folder, game, Some(colours), None).unwrap();
    assert!(f.builds);
    let identity = identity_of(&f.inheritance, &f.current);
    let keys = f.unforked();
    assert!(!keys.is_empty());
    let forked = fork(
        tree,
        &f.path,
        &f.inheritance,
        &keys,
        identity.as_ref(),
        None,
        &f.current,
        game,
    )
    .unwrap();
    tree.files.extend(forked.files);
}

fn without_inherit(tree: &SourceTree, folder: &str) -> SourceTree {
    let mut files = tree.files.clone();
    let path = format!("{folder}{GROUP_FILE}");
    let text = String::from_utf8(files[&path].clone()).unwrap();
    let kept = text.split("\n[inherit]").next().unwrap().to_owned();
    files.insert(path, kept.into_bytes());
    SourceTree { files }
}

#[test]
fn shallow_forked_and_deep_clones_build_the_same() {
    let f = Fixture::new();
    let game = PackageSymbols::new(&f.game);
    let colours = f.colours();
    let shallow = clone_object(&game, Some(&colours), &spec(&[CLONE], false)).unwrap();
    let deep = clone_object(&game, Some(&colours), &spec(&[CLONE], true)).unwrap();
    // The shallow clone is its identity: the group, the OBJD and the catalog strings.
    let files: Vec<&str> = shallow.tree.files.keys().map(String::as_str).collect();
    assert_eq!(
        files,
        [
            "objects/retro-tv/ctss/07D0.toml",
            "objects/retro-tv/ctss/07D0.toml.meta",
            "objects/retro-tv/group.toml",
            "objects/retro-tv/objd/41A7 retro-tv.toml",
            "objects/retro-tv/objd/41A7 retro-tv.toml.meta",
            "package.toml"
        ]
    );
    assert!(deep.tree.files.len() > 10, "{:?}", deep.tree.files.keys());

    let from_shallow = built(&shallow.tree, &game, Some(&colours));
    let from_deep = built(&deep.tree, &game, Some(&colours));
    assert_eq!(english(&from_shallow), english(&from_deep));
    // Forks the same as what they inherit are what a deep clone is made of.
    let report = build(
        &deep.tree,
        &BuildOptions {
            base: Some(&game),
            sima: None,
            colours: Some(&colours),
        },
    )
    .unwrap()
    .report;
    assert!(!report.warnings.iter().any(|w| w.message.contains("revert")));

    let mut forked = shallow.tree;
    fork_all(&mut forked, &shallow.folder, &game, &colours);
    assert_eq!(
        forked.files.keys().collect::<Vec<_>>(),
        deep.tree.files.keys().collect::<Vec<_>>()
    );
    assert_eq!(english(&built(&forked, &game, Some(&colours))), english(&from_shallow));

    // Without its [inherit] table, the deep clone is an ordinary tree building the same.
    let plain = without_inherit(&deep.tree, &deep.folder);
    assert_eq!(english(&built(&plain, &game, None)), english(&from_shallow));

    // The name table keeps every language when inherited.
    let names = local(TypeId::STR, 0x85);
    assert_ne!(from_shallow[&names], from_deep[&names]);
    assert_eq!(
        from_shallow[&names],
        &*f.game.get(&ResourceKey::new(TypeId::STR, TV_GROUP, 0x85, 0)).unwrap()
    );
}

#[test]
fn clones_inherit_the_group_with_their_own_identity() {
    let f = Fixture::new();
    let game = PackageSymbols::new(&f.game);
    let colours = f.colours();
    let shallow = clone_object(&game, Some(&colours), &spec(&[CLONE], false)).unwrap();
    let built = build(
        &shallow.tree,
        &BuildOptions {
            base: Some(&game),
            sima: None,
            colours: Some(&colours),
        },
    )
    .unwrap();
    let r = &built.resources;

    // Every resource of the base's group but the variant's own is copied byte for byte.
    for key in f.game.entries.iter().map(|e| e.key).filter(|k| k.group == TV_GROUP) {
        let copy = r.get(&ResourceKey {
            group: LOCAL_GROUP,
            ..key
        });
        let variant = key.instance == 0x41A8 && matches!(key.type_id, TypeId::OBJD | TypeId::OBJF | TypeId::NREF);
        let identity = key.instance == 0x41A7 && matches!(key.type_id, TypeId::OBJD) || key.type_id == TypeId::NREF;
        match (
            variant,
            identity || key == ResourceKey::new(TypeId::CTSS, TV_GROUP, 0x7D0, 0),
        ) {
            (true, _) => assert!(copy.is_none(), "{key} is the variant's"),
            (false, false) => assert_eq!(**copy.unwrap(), *f.game.get(&key).unwrap(), "{key}"),
            (false, true) => assert!(copy.is_some(), "{key}"),
        }
    }

    let objd = Objd::parse(&r[&local(TypeId::OBJD, 0x41A7)]).unwrap();
    assert_eq!(objd.guid(), CLONE);
    assert_eq!(filename_text(&objd.filename), "Retro TV");
    assert_eq!(objd.field_u32(field::ORIGINAL_GUID), TV);
    assert_eq!(objd.fields[field::PRICE], 300);
    assert_eq!(&*r[&local(TypeId::NREF, 0x41A7)], b"Retro_TV");
    let catalog = StrTable::parse(&r[&local(TypeId::CTSS, 0x7D0)]).unwrap();
    for language in [1, 3] {
        let strings: Vec<&[u8]> = catalog.language(language).map(|e| e.value.as_slice()).collect();
        assert_eq!(strings, [&b"Retro TV"[..], b"An old TV"], "language {language}");
    }

    // The TV's two colour options, re-keyed; not the variant's.
    let mmats: Vec<_> = r.keys().filter(|k| k.type_id == TypeId::MMAT).collect();
    assert_eq!(mmats, [&local(TypeId::MMAT, 0x5000), &local(TypeId::MMAT, 0x5001)]);
    assert_eq!(built.report.recolored, 2);
    for key in mmats {
        let base = Cpf::parse(
            &f.materials
                .get(&ResourceKey {
                    group: 0x1C05_0000,
                    ..*key
                })
                .unwrap(),
        )
        .unwrap();
        let clone = Cpf::parse(&r[key]).unwrap();
        assert_eq!(clone.get_u32("objectGUID"), Some(CLONE));
        let family = clone.get_text("family").unwrap();
        assert_eq!(family, derived_family(CLONE, FAMILY));
        assert_ne!(family, FAMILY);
        let (Cpf::Binary(base), Cpf::Binary(clone)) = (base, clone) else {
            panic!("binary")
        };
        let differ: Vec<String> = base
            .items
            .iter()
            .zip(&clone.items)
            .filter(|(a, b)| a != b)
            .map(|(a, _)| String::from_utf8_lossy(&a.name).into_owned())
            .collect();
        assert_eq!(differ, ["objectGUID", "family"]);
    }

    // The base's GUID in its code is reported, not changed.
    let warnings: Vec<String> = built.report.warnings.iter().map(|w| w.to_string()).collect();
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("BHAV/1001 refers to the base by GUID")),
        "{warnings:?}"
    );
}

#[test]
fn colour_options_follow_the_setting() {
    let f = Fixture::new();
    let game = PackageSymbols::new(&f.game);
    let colours = f.colours();
    let count = |recolors| {
        let mut s = spec(&[CLONE], false);
        s.recolors = recolors;
        let clone = clone_object(&game, Some(&colours), &s).unwrap();
        built(&clone.tree, &game, Some(&colours))
            .keys()
            .filter(|k| k.type_id == TypeId::MMAT)
            .count()
    };
    assert_eq!(count(Recolors::All), 2);
    assert_eq!(count(Recolors::Default), 1);
    assert_eq!(count(Recolors::None), 0);
    assert_eq!(
        derived_family(CLONE, FAMILY),
        derived_family(CLONE, &FAMILY.to_uppercase())
    );
    assert_ne!(derived_family(CLONE, FAMILY), derived_family(CLONE + 1, FAMILY));
}

#[test]
fn a_fork_and_its_revert_build_what_was_built() {
    let f = Fixture::new();
    let game = PackageSymbols::new(&f.game);
    let colours = f.colours();
    let mut clone = clone_object(&game, Some(&colours), &spec(&[CLONE], false)).unwrap();
    let before = built(&clone.tree, &game, Some(&colours));

    let folder = open_folder(&clone.tree, &clone.folder, &game, Some(&colours), None).unwrap();
    let keys = folder.resolve("ttab/81").unwrap();
    assert_eq!(keys, [local(TypeId::TTAB, 0x81)]);
    assert_eq!(folder.resolve("Main").unwrap(), [local(TypeId::BHAV, 0x1001)]);
    let forked = fork(
        &clone.tree,
        &folder.path,
        &folder.inheritance,
        &keys,
        None,
        None,
        &folder.current,
        &game,
    )
    .unwrap();
    let (path, _) = forked.files.iter().next().unwrap();
    assert!(path.starts_with("objects/retro-tv/ttab/0081"), "{path}");
    clone.tree.files.extend(forked.files.clone());
    let report = build(
        &clone.tree,
        &BuildOptions {
            base: Some(&game),
            sima: None,
            colours: Some(&colours),
        },
    )
    .unwrap()
    .report;
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.file == *path && w.message.contains("revert")),
        "{:?}",
        report.warnings
    );
    assert_eq!(built(&clone.tree, &game, Some(&colours)), before);

    // Forking it again is refused; reverting is deleting the file.
    let folder = open_folder(&clone.tree, &clone.folder, &game, Some(&colours), None).unwrap();
    let again = fork(
        &clone.tree,
        &folder.path,
        &folder.inheritance,
        &keys,
        None,
        None,
        &folder.current,
        &game,
    );
    assert!(again.unwrap_err().to_string().contains("forked already"));
    clone.tree.files.remove(path);
    assert_eq!(built(&clone.tree, &game, Some(&colours)), before);
}

#[test]
fn the_build_checks_identity() {
    let f = Fixture::new();
    let game = PackageSymbols::new(&f.game);
    let errors = |tree: &SourceTree| {
        build(
            tree,
            &BuildOptions {
                base: Some(&game),
                sima: None,
                colours: None,
            },
        )
        .err()
        .unwrap()
        .to_string()
    };

    // A tile whose OBJD is inherited would carry the base's GUID.
    let mut clone = clone_object(&game, None, &spec(&[CLONE], false)).unwrap();
    clone.tree.files.retain(|p, _| !p.contains("/objd/"));
    assert!(errors(&clone.tree).contains("is inherited, so it would carry the base's GUID"));

    // A GUID the game uses.
    let taken = clone_object(&game, None, &spec(&[VARIANT], false)).unwrap();
    assert!(errors(&taken.tree).contains("is the game's OBJD"));

    // A base that isn't there, and a build without the game.
    let mut missing = clone_object(&game, None, &spec(&[CLONE], false)).unwrap();
    let path = format!("{}{GROUP_FILE}", missing.folder);
    let text = String::from_utf8(missing.tree.files[&path].clone()).unwrap();
    missing
        .tree
        .files
        .insert(path, text.replace("0x11110001", "0x12345678").into_bytes());
    assert!(errors(&missing.tree).contains("no object in the game has the GUID 0x12345678"));
    let fresh = clone_object(&game, None, &spec(&[CLONE], false)).unwrap();
    let no_game = build(&fresh.tree, &BuildOptions::default());
    assert!(no_game.err().unwrap().to_string().contains("the game is needed"));
}

#[test]
fn an_override_builds_only_its_forks() {
    let f = Fixture::new();
    let game = PackageSymbols::new(&f.game);
    let bcon = "instance = 0x1000\nvalues = [{ value = 5, label = \"b\" }]\n";

    // Shallow: the base's own group, one fork.
    let mut shallow = SourceTree::default();
    for (path, text) in [
        (MANIFEST, "index = \"long\"\nnames = \"game\"\n"),
        (
            "tv/group.toml",
            "group = 0x7F000001\n\n[inherit]\nobject = 0x11110001\n",
        ),
        ("tv/bcon/1000 b.toml", bcon),
    ] {
        shallow.files.insert(path.to_owned(), text.as_bytes().to_vec());
    }
    let (writer, report) = build(
        &shallow,
        &BuildOptions {
            base: Some(&game),
            sima: None,
            colours: None,
        },
    )
    .unwrap()
    .package(Some(&game))
    .unwrap();
    assert_eq!((report.inherited, report.recolored), (0, 0));
    let shallow = Package::parse(writer.write().unwrap()).unwrap();

    // Deep, as `plumb extract` writes it: every resource, the unchanged ones left out.
    let mut deep = unpack(
        &f.game,
        &UnpackOptions {
            groups: Some(&[TV_GROUP]),
            ..UnpackOptions::default()
        },
    )
    .unwrap()
    .tree;
    let path = deep.files.keys().find(|p| p.contains("/bcon/")).unwrap().clone();
    let text = String::from_utf8(deep.files[&path].clone()).unwrap();
    assert!(text.contains("value = 4"));
    deep.files
        .insert(path, text.replace("value = 4", "value = 5").into_bytes());
    let mut manifest = Manifest::of(&deep).unwrap();
    manifest.omit_unchanged = true;
    deep.files.insert(MANIFEST.to_owned(), manifest.to_toml().into_bytes());
    let (writer, _) = build(
        &deep,
        &BuildOptions {
            base: Some(&game),
            sima: None,
            colours: None,
        },
    )
    .unwrap()
    .package(Some(&game))
    .unwrap();
    let deep = Package::parse(writer.write().unwrap()).unwrap();

    let contents = |p: &Package| -> Contents {
        p.entries
            .iter()
            .filter(|e| e.key.type_id != TypeId::DIR)
            .map(|e| (e.key, p.read(e).unwrap().into_owned()))
            .collect()
    };
    let resources = contents(&shallow);
    assert_eq!(
        resources.keys().map(|k| k.type_id).collect::<Vec<_>>(),
        [TypeId::BCON],
        "the labels are the game's"
    );
    assert_eq!(resources, contents(&deep));
}

#[test]
fn inherit_tables_read_back() {
    let inherit = Inherit {
        base: Base::Object(TV),
        recolors: Recolors::Default,
        exclude: vec![(TypeId::OBJD, 0x41AB), (TypeId::MMAT, 0x2E1A_4DE8)],
    };
    let text = format!("group = 0xFFFFFFFF\n{}", inherit.to_toml(Some("TV")));
    assert!(text.contains("exclude = [\"OBJD/41AB\", \"MMAT/2E1A4DE8\"]"), "{text}");
    assert_eq!(
        read_group_file("group.toml", text.as_bytes()).unwrap(),
        (LOCAL_GROUP, Some(inherit))
    );
    assert_eq!(parse_resource("objf/41a7"), Some((TypeId::OBJF, 0x41A7)));
    assert_eq!(parse_resource("STR#/0x85"), Some((TypeId::STR, 0x85)));
    let bad = read_group_file("group.toml", b"group = 1\n[inherit]\nobject = 1\nrecolors = \"some\"\n");
    assert!(bad.unwrap_err().message.contains("recolors"));
}

fn warnings(tree: &SourceTree, game: &PackageSymbols, colours: &ColourOptions) -> Vec<Diagnostic> {
    build(
        tree,
        &BuildOptions {
            base: Some(game),
            sima: None,
            colours: Some(colours),
        },
    )
    .unwrap_or_else(|e| panic!("{e}"))
    .report
    .warnings
}

#[test]
fn a_fork_warns_when_its_base_moves() {
    let f = Fixture::new();
    let game = PackageSymbols::new(&f.game);
    let colours = f.colours();
    let mut clone = clone_object(&game, Some(&colours), &spec(&[CLONE], false)).unwrap();
    let folder = open_folder(&clone.tree, &clone.folder, &game, Some(&colours), None).unwrap();
    let keys = folder.resolve("ttab/81").unwrap();
    let forked = fork(
        &clone.tree,
        &folder.path,
        &folder.inheritance,
        &keys,
        None,
        None,
        &folder.current,
        &game,
    )
    .unwrap();
    let path = forked.files.keys().find(|p| p.ends_with(".toml")).unwrap().clone();
    clone.tree.files.extend(forked.files);

    // The sidecar records the hash of the game's TTAB, and the build is quiet about the fork.
    let base = &folder.inheritance.bases[&keys[0]];
    assert_eq!(forked_from(&clone.tree, &path), Some(fork_base(&[base.hash])));
    let drifted = |w: &Diagnostic| w.message.contains("base's copy has changed");
    assert!(!warnings(&clone.tree, &game, &colours).iter().any(drifted));

    // A game whose TTAB differs moves the base; only the fork of it warns.
    let mut files = game_files();
    let ttab = files.iter_mut().find(|(p, _)| *p == "o/ttab/81.toml").unwrap();
    ttab.1 = "instance = 0x81\nformat = 0x54\n[[interaction]]\naction = 0x1001\n";
    let moved = package(&files);
    let moved_game = PackageSymbols::new(&moved);
    let warnings = warnings(&clone.tree, &moved_game, &colours);
    let drift: Vec<&Diagnostic> = warnings.iter().filter(|w| drifted(w)).collect();
    assert_eq!(drift.len(), 1, "{warnings:?}");
    assert_eq!(drift[0].file, path);

    // Several resources in a file are one hash, whatever the order they were written in.
    let (a, b) = ([1u8; 16], [2u8; 16]);
    assert_eq!(fork_base(&[a, b]), fork_base(&[a, b]));
    assert_ne!(fork_base(&[a, b]), fork_base(&[a]));
    assert_eq!(fork_base(&[a]), plumb_core::hash::to_hex(&a));

    // An unreadable sidecar is a warning too.
    clone.tree.files.insert(format!("{path}.meta"), b"[fork\n".to_vec());
    let broken = self::warnings(&clone.tree, &game, &colours);
    assert!(broken.iter().any(|w| w.file == format!("{path}.meta")), "{broken:?}");
}

#[test]
fn a_group_inherit_overrides_a_library_in_place() {
    let package = game_with_globals();
    let game = PackageSymbols::new(&package);
    let colours = ColourOptions::default();

    // An object's group names its lead; any other group names itself.
    let (tv_folder, tv_toml) = override_folder(&game, TV_GROUP).unwrap();
    assert!(tv_toml.contains("object = 0x11110001"), "{tv_toml}");
    let unpacked = unpack(
        &package,
        &UnpackOptions {
            groups: Some(&[TV_GROUP]),
            ..UnpackOptions::default()
        },
    )
    .unwrap();
    assert!(unpacked.tree.files.contains_key(&format!("{tv_folder}{GROUP_FILE}")));
    let (folder, group_toml) = override_folder(&game, GLOBAL_GROUP).unwrap();
    assert!(group_toml.starts_with("group = 0x7FD46CD0\n"), "{group_toml}");
    assert!(group_toml.contains("\n[inherit]\ngroup = 0x7FD46CD0"), "{group_toml}");
    assert!(override_folder(&game, 0x1234).is_err());

    let mut tree = SourceTree::default();
    let manifest = Manifest {
        index: IndexFormat::Long,
        names: Names::Game,
        omit_unchanged: true,
    };
    tree.files.insert(MANIFEST.to_owned(), manifest.to_toml().into_bytes());
    tree.files
        .insert(format!("{folder}{GROUP_FILE}"), group_toml.into_bytes());
    let opened = open_folder(&tree, &folder, &game, Some(&colours), None).unwrap();
    assert_eq!(opened.inherit.base, Base::Group(GLOBAL_GROUP));
    assert!(opened.inheritance.is_override && opened.inheritance.tiles.is_empty());
    let helper = ResourceKey::new(TypeId::BHAV, GLOBAL_GROUP, 0x100, 0);
    assert_eq!(opened.unforked(), [helper]);
    assert_eq!(opened.resolve("BHAV/7FD46CD0/100").unwrap(), [helper]);
    assert_eq!(opened.resolve("Helper").unwrap(), [helper]);

    // Nothing is built until a tree is forked, and only the edited tree is.
    let packaged = |tree: &SourceTree| {
        let built = build(
            tree,
            &BuildOptions {
                base: Some(&game),
                sima: None,
                colours: None,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let (writer, _) = built.package(Some(&game)).unwrap();
        let package = Package::parse(writer.write().unwrap()).unwrap();
        let keys: Vec<ResourceKey> = package
            .entries
            .iter()
            .map(|e| e.key)
            .filter(|k| k.type_id != TypeId::DIR)
            .collect();
        keys
    };
    assert!(packaged(&tree).is_empty());
    let forked = fork(
        &tree,
        &opened.path,
        &opened.inheritance,
        &[helper],
        None,
        None,
        &opened.current,
        &game,
    )
    .unwrap();
    let path = forked.files.keys().find(|p| p.ends_with(".sasm")).unwrap().clone();
    tree.files.extend(forked.files);
    assert!(packaged(&tree).is_empty(), "an unchanged fork builds nothing");
    let text = String::from_utf8(tree.files[&path].clone()).unwrap();
    assert!(text.contains("true else true"), "{text}");
    tree.files
        .insert(path, text.replace("true else true", "false else true").into_bytes());
    assert_eq!(packaged(&tree), [helper]);

    // A group inherit is for overriding that group alone.
    let build_error = |text: &str| {
        let mut tree = SourceTree {
            files: tree.files.clone(),
        };
        tree.files
            .insert(format!("{folder}{GROUP_FILE}"), text.as_bytes().to_vec());
        build(
            &tree,
            &BuildOptions {
                base: Some(&game),
                sima: None,
                colours: None,
            },
        )
        .err()
        .unwrap()
        .to_string()
    };
    assert!(build_error("group = 0x7FD46CD0\n\n[inherit]\ngroup = 0x7F000001\n").contains("group must be 0x7F000001"));
    assert!(build_error("group = 0x7FD46CD1\n\n[inherit]\ngroup = 0x7FD46CD1\n").contains("nothing in group"));
    assert!(
        build_error("group = 0x7FD46CD0\n\n[inherit]\ngroup = 0x7FD46CD0\nrecolors = \"all\"\n").contains("recolors")
    );
    assert!(
        build_error("group = 0x7FD46CD0\n\n[inherit]\ngroup = 0x7FD46CD0\nobject = 0x11110001\n").contains("not both")
    );
}

#[test]
fn keys_are_read_with_or_without_plumb() {
    let key = ResourceKey::new(TypeId::BHAV, 0x7FD4_6CD0, 0x105, 0);
    assert_eq!(parse_key("BHAV/7FD46CD0/105"), Some(key));
    assert_eq!(parse_key("plumb:bhav/0x7FD46CD0/0x105"), Some(key));
    assert_eq!(
        parse_key("plumb:STR#/7F03B3AF/85"),
        Some(ResourceKey::new(TypeId::STR, 0x7F03_B3AF, 0x85, 0))
    );
    assert_eq!(
        parse_key("TXTR/1C0532FA/FF9696D7/D14C2A38"),
        Some(ResourceKey::new(TypeId::TXTR, 0x1C05_32FA, 0xFF96_96D7, 0xD14C_2A38))
    );
    for bad in ["BHAV/105", "nonsense/1/2", "BHAV/zz/1", "BHAV/1/2/3/4", ""] {
        assert_eq!(parse_key(bad), None, "{bad}");
    }
}

#[test]
fn a_lineage_lists_inherited_forked_and_added_parts() {
    let f = Fixture::new();
    let game = PackageSymbols::new(&f.game);
    let colours = f.colours();
    let mut clone = clone_object(&game, Some(&colours), &spec(&[CLONE], false)).unwrap();
    let folder = open_folder(&clone.tree, &clone.folder, &game, Some(&colours), None).unwrap();
    let ttab = folder.resolve("ttab/81").unwrap();
    let forked = fork(
        &clone.tree,
        &folder.path,
        &folder.inheritance,
        &ttab,
        None,
        None,
        &folder.current,
        &game,
    )
    .unwrap();
    clone.tree.files.extend(forked.files);
    let added = format!("{}bcon/2000.toml", clone.folder);
    clone
        .tree
        .files
        .insert(added.clone(), b"instance = 0x2000\nvalues = [{ value = 1 }]\n".to_vec());

    let lineage = |tree: &SourceTree, game: &PackageSymbols| {
        let folder = open_folder(tree, &clone.folder, game, Some(&colours), None).unwrap();
        folder.lineage(tree, game)
    };
    let l = lineage(&clone.tree, &game);
    assert_eq!(
        (l.group, l.base, l.base_group),
        (LOCAL_GROUP, Base::Object(TV), TV_GROUP)
    );
    assert!(l.builds && !l.is_override && l.diagnostics.iter().all(|d| !d.message.contains("changed")));
    let part = |key: ResourceKey| l.parts.iter().find(|p| p.key == key).unwrap();

    let t = part(ttab[0]);
    assert_eq!(t.status, PartStatus::Forked);
    assert_eq!(t.base.unwrap().key.group, TV_GROUP);
    assert_eq!(
        t.forked_from.as_deref(),
        Some(fork_base(&[t.base.unwrap().hash]).as_str())
    );
    assert!(t.same && !t.drift && t.fork_hash.is_some() && t.file.as_deref().unwrap().contains("ttab"));

    let b = part(local(TypeId::BCON, 0x2000));
    assert_eq!(
        (b.status, b.base, b.file.as_deref()),
        (PartStatus::Added, None, Some(added.as_str()))
    );
    let i = part(local(TypeId::BCON, 0x1000));
    assert_eq!(
        (i.status, i.file.as_deref(), i.fork_hash.as_deref()),
        (PartStatus::Inherited, None, None)
    );
    assert!(i.base.is_some());
    // The tile's OBJD is forked at creation with the clone's GUID.
    assert_eq!(part(local(TypeId::OBJD, 0x41A7)).status, PartStatus::Forked);
    assert_eq!(l.tiles.len(), 1);
    assert_eq!(l.tiles[0].base_guid, TV);
    assert_eq!(
        l.tiles[0].own.as_ref().map(|o| (o.0, o.1.as_str())),
        Some((CLONE, "Retro TV"))
    );
    // A swatch re-keyed from the base is a part of its own, with the base's key.
    let swatch: Vec<_> = l.parts.iter().filter(|p| p.key.type_id == TypeId::MMAT).collect();
    assert_eq!(swatch.len(), 2);
    assert!(
        swatch
            .iter()
            .all(|p| p.status == PartStatus::Inherited && p.base.unwrap().key.group == 0x1C05_0000)
    );
    // The inherited tree naming the base's GUID, and the library.
    assert!(
        l.base_guid_refs
            .iter()
            .any(|r| r.key == local(TypeId::BHAV, 0x1001) && r.guid == TV && r.file.is_none())
    );
    assert_eq!(
        l.library.as_ref().unwrap().group,
        plumb_core::hash::group_hash(b"TestGlobals")
    );
    assert_eq!(l.with_status(PartStatus::Added).count(), 1);
    assert_eq!(l.drifted().count(), 0);

    // When the game's TTAB changes, the fork shows it.
    let mut files = game_files();
    let moved = files.iter_mut().find(|(p, _)| *p == "o/ttab/81.toml").unwrap();
    moved.1 = "instance = 0x81\nformat = 0x54\n[[interaction]]\naction = 0x1001\n";
    let moved = package(&files);
    let l = lineage(&clone.tree, &PackageSymbols::new(&moved));
    let drifted: Vec<ResourceKey> = l.drifted().map(|p| p.key).collect();
    assert_eq!(drifted, ttab);
    let t = l.parts.iter().find(|p| p.key == ttab[0]).unwrap();
    assert_ne!(
        t.forked_from.as_deref(),
        Some(fork_base(&[t.base.unwrap().hash]).as_str())
    );
}
