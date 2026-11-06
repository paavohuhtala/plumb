use super::*;
use crate::sdsc::field;
use crate::{Hood, fixture, layout};

struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn setup(name: &str) -> (Root, HoodFolder, Copies) {
    let root = std::env::temp_dir().join(format!("plumb-save-copy-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    fixture::write(&root.join("user")).unwrap();
    let folder = layout::user_hoods(&root.join("user")).remove(0);
    let copies = Copies::new(&root.join("saves"), Some(&root.join("user"))).unwrap();
    (Root(root), folder, copies)
}

fn request(target: &str, field: &str, value: i32) -> EditRequest {
    EditRequest {
        target: target.into(),
        field: field.into(),
        value,
    }
}

fn hood_of(folder: &HoodFolder) -> Hood {
    Hood::read(&read::package(&folder.main_package()).unwrap().1)
}

#[test]
fn copies_live_outside_the_user_data_root() {
    let root = std::env::temp_dir().join("plumb-save-copy-outside");
    assert!(Copies::new(&root.join("user/saves"), Some(&root.join("user"))).is_err());
    assert!(Copies::new(&root.join("USER").join("x"), Some(&root.join("user"))).is_err());
    assert!(Copies::new(&root.join("saves"), Some(&root.join("user"))).is_ok());
}

#[test]
fn edits_a_copy_and_leaves_the_neighbourhood_alone() {
    let (root, folder, copies) = setup("edit");
    let original = std::fs::read(folder.main_package()).unwrap();
    let mut copy = copies.create(&folder, None).unwrap();
    assert_eq!(copies.list().len(), 1);
    assert!(
        copy.manifest
            .files
            .iter()
            .any(|f| f.path == "N001/N001_Neighborhood.package")
    );
    assert!(
        copy.manifest
            .files
            .iter()
            .any(|f| f.path == "N001/Characters/N001_User00000.package")
    );
    assert!(copy.changed_files().is_empty());

    copy.edit(&[
        request("plumb:sim/N001/0x0001", "skills.cooking", 1000),
        request("plumb:family/N001/1", "funds", -5),
    ])
    .unwrap_err();
    assert!(copy.edits.edits.is_empty(), "a failed transaction writes nothing");

    let made = copy
        .edit(&[
            request("plumb:sim/N001/0x0001", "skills.cooking", 1000),
            request(&format!("plumb:relationship/N001/1/2?copy={}", copy.id), "daily", -20),
            request("plumb:family/N001/1", "funds", 5),
        ])
        .unwrap();
    assert_eq!((made[0].old, made[0].new), (400, 1000));
    assert_eq!(copy.changed_files(), ["N001/N001_Neighborhood.package"]);
    copy.verify().unwrap();

    let edited = hood_of(&copy.folder());
    assert_eq!(edited.sims[&1].word(field::COOKING), 1000);
    assert_eq!(edited.relationships[&(1, 2)].daily(), -20);
    assert_eq!(edited.families[&1].funds, 5);
    assert_eq!(hood_of(&folder).sims[&1].word(field::COOKING), 400);
    assert_eq!(std::fs::read(folder.main_package()).unwrap(), original);

    // Reopened from disk, the copy has its edits; setting a field back drops its edit.
    let mut copy = copies.open(&copy.id).unwrap();
    assert_eq!(copy.edits.edits.len(), 3);
    copy.edit(&[request("plumb:sim/N001/1", "skills.cooking", 900)])
        .unwrap();
    assert_eq!(copy.edits.edits[0].old, 400);
    copy.edit(&[
        request("plumb:sim/N001/1", "skills.cooking", 400),
        request("plumb:relationship/N001/1/2", "daily", 60),
        request("plumb:family/N001/1", "funds", 20_000),
    ])
    .unwrap();
    assert!(copy.edits.edits.is_empty());
    assert!(copy.changed_files().is_empty());

    assert!(
        copy.edit(&[request("plumb:sim/N001/1", "skills.cooking", 1001)])
            .is_err()
    );
    assert!(copy.edit(&[request("plumb:sim/N002/1", "skills.cooking", 1)]).is_err());
    assert!(copy.edit(&[request("plumb:sim/N001/7", "skills.cooking", 1)]).is_err());
    assert!(
        copy.edit(&[request("plumb:relationship/N001/1/3", "daily", 1)])
            .is_err()
    );

    let id = copy.id.clone();
    copy.discard().unwrap();
    assert!(copies.open(&id).is_err());
    assert!(root.0.join("user/Neighborhoods/N001").is_dir());
}

#[test]
fn rebases_onto_a_newer_save() {
    let (_root, folder, copies) = setup("rebase");
    let mut copy = copies.create(&folder, None).unwrap();
    assert!(copy.changed_since(&folder, None).unwrap().is_empty());
    copy.edit(&[
        request("plumb:sim/N001/1", "skills.cooking", 1000),
        request("plumb:sim/N001/2", "skills.logic", 500),
    ])
    .unwrap();

    // The game plays on: Bob learns logic in the neighbourhood itself (a temp folder here).
    let (_, package) = read::package(&folder.main_package()).unwrap();
    let address: crate::Address = "plumb:sim/N001/2".parse().unwrap();
    let logic = crate::fields::find("sim", "skills.logic").unwrap();
    let entry = edit::entry_of(&package, &address).unwrap();
    let changes = [(entry.key, logic.write(&package.read(entry).unwrap(), 300).unwrap())].into();
    std::fs::write(folder.main_package(), rebuild::rebuild(&package, &changes).unwrap()).unwrap();
    assert_eq!(
        copy.changed_since(&folder, None).unwrap(),
        ["N001/N001_Neighborhood.package"]
    );

    let rebased = copy.rebase(&folder, None).unwrap();
    assert_eq!(rebased.replayed.len(), 1);
    assert_eq!(rebased.conflicts.len(), 1);
    assert_eq!(rebased.conflicts[0].now, Some(300));
    assert!(copy.changed_since(&folder, None).unwrap().is_empty());
    let hood = hood_of(&copy.folder());
    assert_eq!(hood.sims[&1].word(field::COOKING), 1000);
    assert_eq!(hood.sims[&2].word(field::LOGIC), 300);
    copy.verify().unwrap();
    assert!(!copy.dir.join("base.new").exists() && !copy.dir.join("base.old").exists());
}

#[test]
fn ids_are_unique() {
    let (_root, folder, copies) = setup("ids");
    let a = copies.create(&folder, None).unwrap();
    let b = copies.create(&folder, None).unwrap();
    assert_ne!(a.id, b.id);
    assert_eq!(a.id.len(), "2026-11-06-1915".len());
    assert!(b.id.starts_with(&a.id[..10]));
}
