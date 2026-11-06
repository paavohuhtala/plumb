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
    package(&[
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
    ])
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
