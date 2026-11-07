//! The cloning plans over a fixture install: an objects.package with a TV and its tree.

use std::path::{Path, PathBuf};

use plumb_api as api;
use plumb_db::IndexPaths;
use plumb_source::{BuildOptions, SourceTree, build};

use super::*;

const TV_GROUP: &str = "7F000001";

fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plumb-cloning-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// An install whose objects.package holds a TV, and the setup reading it.
fn install(test: &str) -> (PathBuf, Setup) {
    let dir = scratch(test);
    let files = [
        ("tv/group.toml", "group = 0x7F000001\n"),
        (
            "tv/objd/41A7.toml",
            "instance = 0x41A7\nname = \"TV\"\nversion = 0x8C\ntype = \"normal\"\nguid = 0x11110001\n\
             interaction_table_id = 0x81\ncatalog_strings_id = 0x7D0\nprice = 300\nname_reference = \"tv\"\n",
        ),
        ("tv/objf/41A7.toml", "instance = 0x41A7\ninit = 0x1000\n"),
        (
            "tv/bhav/1000.sasm",
            "bhav 0x1000 \"Init\" { local[0] = 1 -> true else true }\n",
        ),
        (
            "tv/ttab/81.toml",
            "instance = 0x81\nformat = 0x54\n[[interaction]]\naction = 0x1000\n",
        ),
        ("tv/ttas/81.toml", "instance = 0x81\nen-us = [\"Watch\"]\n"),
        (
            "tv/ctss/7D0.toml",
            "instance = 0x7D0\nen-us = [\"Television\", \"A TV\"]\n",
        ),
    ];
    let mut tree = SourceTree::default();
    tree.files.insert(
        "package.toml".into(),
        b"index = \"long\"\nnames = \"package\"\n".to_vec(),
    );
    for (path, text) in files {
        tree.files.insert(path.into(), text.as_bytes().to_vec());
    }
    let (writer, _) = build(&tree, &BuildOptions::default()).unwrap().package(None).unwrap();
    let package = dir.join("Double Deluxe/Base/TSData/Res/Objects/objects.package");
    std::fs::create_dir_all(package.parent().unwrap()).unwrap();
    std::fs::write(&package, writer.write().unwrap()).unwrap();
    let setup = Setup {
        game_dir: dir.clone(),
        user_dir: None,
        paths: IndexPaths::new(&dir, None, Some(&dir.join("game.db"))).unwrap(),
        game_language: None,
        languages: Vec::new(),
        annotations: Vec::new(),
        library: Vec::new(),
        editor: None,
        saves_dir: None,
    };
    (dir, setup)
}

fn clone_request(out: &Path, dry_run: bool) -> api::CloneRequest {
    api::CloneRequest {
        base: "television".to_owned(),
        out: out.to_string_lossy().into_owned(),
        name: "Retro TV".to_owned(),
        description: Some("An old TV".to_owned()),
        guid: None,
        group: None,
        recolors: api::RecolorsChoice::All,
        deep: false,
        dry_run,
    }
}

fn open(_: &Path) -> Result<()> {
    Ok(())
}

#[test]
fn plans_and_makes_a_clone_then_forks_and_reverts_a_part() {
    let (dir, setup) = install("flow");
    let env = Env::new(&setup, open);
    let out = dir.join("retro");

    // A dry run lists the files and writes none.
    let plan = plan_clone(&env, &clone_request(&out, true)).unwrap();
    assert!(!plan.applied && !out.exists());
    assert_eq!(plan.tiles.len(), 1);
    assert_ne!(plan.tiles[0].guid, plan.tiles[0].base_guid);
    assert!(
        plan.files
            .iter()
            .any(|f| f.path == "package.toml" && f.action == api::FileAction::Create)
    );
    assert!(plan.files.iter().all(|f| f.text.is_some()));
    let shown = text::clone_plan(&plan);
    assert!(
        shown.contains("would clone") && shown.contains("create package.toml"),
        "{shown}"
    );

    // The same request writes them.
    let made = plan_clone(&env, &clone_request(&out, false)).unwrap();
    assert!(made.applied && out.join("package.toml").is_file());
    assert_eq!(made.files, plan.files);
    let again = plan_clone(&env, &clone_request(&out, false));
    assert!(again.unwrap_err().downcast_ref::<BadRequest>().is_some());

    // Its lineage names the base and what it forked at creation.
    let request = api::LineageRequest {
        folder: out.to_string_lossy().into_owned(),
    };
    let l = lineage(&env, &request).unwrap();
    assert_eq!(
        (l.base_kind, l.base, l.is_override),
        (api::BaseKind::Object, 0x1111_0001, false)
    );
    assert!(
        l.builds && l.drifted == 0 && l.inherited > 0 && l.forked >= 2 && l.added == 0,
        "{l:?}"
    );
    assert_eq!(l.tiles[0].name.as_deref(), Some("Retro TV"));
    let ttab = l.parts.iter().find(|p| p.key.starts_with("TTAB/")).unwrap();
    assert_eq!((ttab.status, ttab.file.as_deref()), (api::PartStatus::Inherited, None));
    assert!(
        ttab.base_key
            .as_deref()
            .unwrap()
            .starts_with(&format!("plumb:TTAB/{TV_GROUP}/"))
    );
    let shown = text::lineage(&l);
    assert!(
        shown.contains("clones the game's object 0x11110001") && shown.contains("inherited: "),
        "{shown}"
    );

    // Forking a part: planned, then written with its sidecar.
    let folder = out.join(l.folder.trim_end_matches('/'));
    let fork = api::ForkRequest {
        folder: folder.to_string_lossy().into_owned(),
        resources: vec!["TTAB/81".to_owned()],
        all: false,
        dry_run: true,
    };
    let plan = plan_fork(&env, &fork).unwrap();
    assert_eq!(plan.parts, ["TTAB/0081"]);
    assert!(!plan.applied && plan.files.len() == 2);
    let path = plan
        .files
        .iter()
        .find(|f| !f.path.ends_with(".meta"))
        .unwrap()
        .path
        .clone();
    assert!(!out.join(&path).exists());
    let done = plan_fork(
        &env,
        &api::ForkRequest {
            dry_run: false,
            ..fork.clone()
        },
    )
    .unwrap();
    assert!(done.applied && out.join(&path).is_file() && out.join(format!("{path}.meta")).is_file());
    let none = plan_fork(&env, &api::ForkRequest { dry_run: false, ..fork }).unwrap_err();
    assert!(format!("{none:#}").contains("forked already"), "{none:#}");

    let l = lineage(&env, &request).unwrap();
    let ttab = l.parts.iter().find(|p| p.key.starts_with("TTAB/")).unwrap();
    assert_eq!(
        (ttab.status, ttab.drift, ttab.same),
        (api::PartStatus::Forked, false, true)
    );
    assert_eq!(ttab.forked_from, ttab.base_hash);

    // Reverting it, planned and then done.
    let revert = api::RevertRequest {
        paths: vec![out.join(&path).to_string_lossy().into_owned()],
        folder: None,
        dry_run: true,
    };
    let plan = plan_revert(&env, &revert).unwrap();
    assert_eq!(plan.files.len(), 2);
    assert!(plan.files.iter().all(|f| f.action == api::FileAction::Delete));
    assert!(out.join(&path).is_file());
    let done = plan_revert(
        &env,
        &api::RevertRequest {
            dry_run: false,
            ..revert
        },
    )
    .unwrap();
    assert!(done.applied && !out.join(&path).exists() && !out.join(format!("{path}.meta")).exists());

    // A part by name in its folder.
    let by_part = api::RevertRequest {
        paths: vec!["TTAB/81".to_owned()],
        folder: Some(folder.to_string_lossy().into_owned()),
        dry_run: true,
    };
    assert!(
        plan_revert(&env, &by_part)
            .unwrap_err()
            .downcast_ref::<BadRequest>()
            .is_some()
    );
}

#[test]
fn forks_the_games_resource_by_key_into_a_new_tree() {
    let (dir, setup) = install("keys");
    let env = Env::new(&setup, open);
    let root = dir.join("override");
    let fork = api::ForkRequest {
        folder: root.to_string_lossy().into_owned(),
        resources: vec![format!("BHAV/{TV_GROUP}/1000")],
        all: false,
        dry_run: false,
    };
    let plan = plan_fork(&env, &fork).unwrap();
    assert!(plan.applied && root.join("package.toml").is_file(), "{plan:?}");
    assert_eq!(plan.parts, [format!("BHAV/{TV_GROUP}/1000")]);
    let group = plan.files.iter().find(|f| f.path.ends_with("group.toml")).unwrap();
    assert!(group.text.as_deref().unwrap().contains("object = 0x11110001"));

    let l = lineage(
        &env,
        &api::LineageRequest {
            folder: root.to_string_lossy().into_owned(),
        },
    )
    .unwrap();
    assert!(l.is_override && l.forked == 1, "{l:?}");

    // Not in the game, not a key, and not a group folder.
    for (resource, what) in [
        (format!("BHAV/{TV_GROUP}/1234"), "the game has no"),
        ("TTAB/81".to_owned(), "is not TYPE/GROUP/INSTANCE"),
    ] {
        let request = api::ForkRequest {
            resources: vec![resource],
            ..fork.clone()
        };
        let error = plan_fork(&env, &request).unwrap_err();
        assert!(format!("{error:#}").contains(what), "{error:#}");
    }
}

#[test]
fn refuses_forbidden_folders_and_puts_back_what_a_failed_write_changed() {
    let (dir, setup) = install("guard");
    let forbidden = dir.join("Documents");
    let env = Env::new(&setup, |p| {
        if p.starts_with(&forbidden) {
            bail!(BadRequest(format!("{} is forbidden", p.display())));
        }
        Ok(())
    });
    let error = plan_clone(&env, &clone_request(&forbidden.join("clone"), false)).unwrap_err();
    assert!(format!("{error:#}").contains("forbidden"));
    assert!(!forbidden.exists());

    // The second file can't be written, so the first goes back.
    let root = dir.join("tree");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("kept.txt"), "before").unwrap();
    std::fs::write(root.join("blocked"), "a file").unwrap();
    let changes = Changes {
        write: BTreeMap::from([
            ("kept.txt".to_owned(), b"after".to_vec()),
            ("new/file.txt".to_owned(), b"new".to_vec()),
            ("blocked/inside.txt".to_owned(), b"never".to_vec()),
        ]),
        delete: BTreeSet::new(),
    };
    assert!(changes.apply(&env, &root).is_err());
    assert_eq!(std::fs::read_to_string(root.join("kept.txt")).unwrap(), "before");
    assert!(!root.join("new").exists());
}

#[test]
fn line_diffs_show_the_lines_that_changed() {
    assert_eq!(
        line_diff("a = 1\nb = 2\nc = 3\n", "a = 1\nb = 5\nc = 3\n"),
        "@@ -2,1 +2,1 @@\n-b = 2\n+b = 5\n"
    );
    assert_eq!(line_diff("a\n", "a\nb\n"), "@@ -2,0 +2,1 @@\n+b\n");
}
