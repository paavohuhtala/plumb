//! Source trees with `.sima` files: unpacking, converting and building.

use plumb_core::{Package, TypeId};
use plumb_source::sima::Sima;
use plumb_source::{BuildOptions, GROUP_FILE, MANIFEST, PackageSymbols, SourceTree, UnpackOptions};
use sima_source::Compiler;

/// An object whose tree "A" reads what "B" leaves in temp 0, and "B" alone.
fn sasm_tree() -> SourceTree {
    let mut tree = SourceTree::default();
    for (path, text) in [
        (MANIFEST, "index = \"long\"\nnames = \"package\"\n"),
        (&format!("o/{GROUP_FILE}") as &str, "group = 0xFFFFFFFF\n"),
        (
            "o/objd/1.toml",
            "instance = 0x41A7\nversion = 0x8C\ntype = \"normal\"\nguid = 1\n",
        ),
        (
            "o/bhav/1000 a.sasm",
            "bhav 0x1000 \"A\" {\n    locals 1\n\n    call private 0x1001 () -> n1 else false\nn1:\n    local[0] = temp[0]\n    me.attr[0] = local[0] -> true\n}\n",
        ),
        (
            "o/bhav/1001 b.sasm",
            "bhav 0x1001 \"B\" {\n    temp[0] = 3 -> true\n}\n",
        ),
    ] {
        tree.files.insert(path.to_owned(), text.as_bytes().to_vec());
    }
    tree
}

fn package(tree: &SourceTree) -> Package {
    let (writer, _) = plumb_source::build(tree, &Default::default())
        .unwrap()
        .package(None)
        .unwrap();
    Package::parse(writer.write().unwrap()).unwrap()
}

#[test]
fn unpacked_sima_builds_to_equivalent_trees() {
    let package = package(&sasm_tree());
    let unpacked = plumb_source::unpack(
        &package,
        &UnpackOptions {
            sima: Some(&Compiler),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!((unpacked.sima, unpacked.sasm), (2, 0), "{:?}", unpacked.kept_sasm);
    let a = unpacked
        .tree
        .files
        .iter()
        .find(|(p, _)| p.ends_with("1000 a.sima"))
        .map(|(_, d)| String::from_utf8_lossy(d).into_owned())
        .unwrap();
    assert!(a.contains("= b()?;"), "{a}");
    let built = plumb_source::build(&unpacked.tree, &with_sima()).unwrap();
    let symbols = PackageSymbols::new(&package);
    for key in package.entries_of_type(TypeId::BHAV).map(|e| e.key) {
        assert_eq!(
            Compiler.equivalent(&package, &symbols, key, &built.resources[&key]),
            Ok(())
        );
    }
}

#[test]
fn converting_one_tree_keeps_its_callee_as_sasm() {
    let mut tree = sasm_tree();
    let converted = sima_source::convert(&mut tree, None, Some(&["o/bhav/1000 a.sasm".to_owned()])).unwrap();
    assert_eq!(converted.sima.len(), 1, "{:?}", converted.kept);
    assert!(tree.files.contains_key("o/bhav/1000 a.sima"));
    assert!(tree.files.contains_key("o/bhav/1001 b.sasm"));
    // "A" binds the result of "B", which is `.sasm` and called only from "A".
    let text = String::from_utf8_lossy(&tree.files["o/bhav/1000 a.sima"]).into_owned();
    assert!(text.contains("= b()?;"), "{text}");
    plumb_source::build(&tree, &with_sima()).unwrap();
}

#[test]
fn a_tree_has_one_source() {
    let mut tree = sasm_tree();
    tree.files.insert(
        "o/bhav/1001 b.sima".to_owned(),
        b"#[bhav(0x1001, name = \"B\")]\nfn b() -> bool {\n    true\n}\n".to_vec(),
    );
    let e = plumb_source::build(&tree, &with_sima()).err().unwrap();
    assert!(e.to_string().contains("a tree has one source"), "{e}");
    let e = plumb_source::build(&tree, &Default::default()).err().unwrap();
    assert!(e.to_string().contains("needs Plumb's Sima compiler"), "{e}");
}

#[test]
fn sima_trees_without_an_instance_are_allocated() {
    let mut tree = sasm_tree();
    tree.files.insert(
        "o/bhav/wave.sima".to_owned(),
        b"fn wave() -> bool {\n    me.attr[1] = 1;\n    true\n}\n".to_vec(),
    );
    let built = plumb_source::build(&tree, &with_sima()).unwrap();
    let (path, key, name) = &built.report.allocated[0];
    assert_eq!(
        (path.as_str(), key.instance, name.as_str()),
        ("o/bhav/wave.sima.meta", 0x1002, "wave")
    );
}

#[test]
fn a_sima_tree_without_declared_results_returns_what_its_callers_read() {
    let mut tree = sasm_tree();
    for path in ["o/bhav/1000 a.sasm", "o/bhav/1001 b.sasm"] {
        tree.files.remove(path);
    }
    for (path, text) in [
        (
            "o/bhav/1000 a.sima",
            "#[bhav(0x1000, name = \"A\")]\nfn a(me) -> bool {\n    let x = b()?;\n    me.attr[0] = x;\n    true\n}\n",
        ),
        (
            "o/bhav/1001 b.sima",
            "#[bhav(0x1001, name = \"B\")]\nfn b() -> bool {\n    temp[0] = 3;\n    true\n}\n",
        ),
    ] {
        tree.files.insert(path.to_owned(), text.as_bytes().to_vec());
    }
    let built = plumb_source::build(&tree, &with_sima()).unwrap();
    let (_, a) = built
        .resources
        .iter()
        .find(|(k, _)| k.type_id == TypeId::BHAV && k.instance == 0x1000)
        .unwrap();
    let a = plumb_resources::Bhav::parse(a).unwrap();
    assert_eq!(a.nodes.len(), 3, "the call, the copy of temp 0 and the write");
}

/// A guard that reaches a yielding primitive, here through a call, is reported; one that
/// doesn't isn't.
#[test]
fn guards_that_can_yield_are_found() {
    let mut tree = sasm_tree();
    for (path, text) in [
        (
            "o/bhav/1002 wait.sasm",
            "bhav 0x1002 \"Wait\" {\n    args 1\n\n    idle_for_input(ticks: param[0]) -> true else true\n}\n",
        ),
        (
            "o/bhav/1003 guard.sasm",
            "bhav 0x1003 \"Guard\" {\n    call private 0x1002 () -> true else false\n}\n",
        ),
        (
            "o/ttab/81.toml",
            "instance = 0x81\nformat = 0x54\n[[interaction]]\naction = 0x1000\nguard = 0x1001\n[[interaction]]\naction = 0x1000\nguard = 0x1003\n",
        ),
    ] {
        tree.files.insert(path.to_owned(), text.as_bytes().to_vec());
    }
    let package = package(&tree);
    let symbols = PackageSymbols::new(&package);
    let guards = sima_source::yielding_guards(&package, &symbols);
    assert_eq!(
        guards.iter().map(|g| (g.interaction, g.guard)).collect::<Vec<_>>(),
        [(1, 0x1003)]
    );
}

#[test]
fn converting_keeps_the_comments_of_the_sasm() {
    let mut tree = sasm_tree();
    tree.files.insert(
        "o/bhav/1000 a.sasm".to_owned(),
        b"// Reads what B leaves.\nbhav 0x1000 \"A\" {\n    locals 1\n\n    // Ask B first.\n    call private 0x1001 () -> n1 else false\nn1:\n    local[0] = temp[0]  // the answer\n    me.attr[0] = local[0] -> true\n    // The end.\n}\n"
            .to_vec(),
    );
    let converted = sima_source::convert(&mut tree, None, None).unwrap();
    assert_eq!(converted.sima.len(), 2, "{:?}", converted.kept);
    let text = String::from_utf8_lossy(&tree.files["o/bhav/1000 a.sima"]).into_owned();
    for comment in [
        "// Reads what B leaves.\n#[bhav",
        "// Ask B first.\n",
        "// the answer\n",
        "    // The end.\n}",
    ] {
        assert!(text.contains(comment), "{comment:?} in\n{text}");
    }
    plumb_source::build(&tree, &with_sima()).unwrap();
}

/// Build options with Sima's compiler.
fn with_sima() -> BuildOptions<'static> {
    BuildOptions {
        sima: Some(&Compiler),
        ..BuildOptions::default()
    }
}
