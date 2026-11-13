//! The decompiler over the committed fixtures: each stripped chunk decompiles to a committed
//! `<name>.dec.lua`, which `luac -s` compiles back to the same bytes (checked with a Lua 5.0
//! `luac` when `LUAC50` names one, since the default tests don't run external programs).
//!
//! `LUA50_BLESS=1 cargo test -p lua50 --test decompile` rewrites the `.dec.lua` files.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use lua50::decompile::{decompile, decompile_with};
use lua50::{Chunk, Constant, OpCode};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// The stripped fixtures' names.
fn names() -> Vec<String> {
    let mut out: Vec<_> = fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".luac") && !n.ends_with(".full.luac"))
        .map(|n| n.trim_end_matches(".luac").to_owned())
        .collect();
    out.sort();
    out
}

fn chunk(name: &str) -> (Vec<u8>, Chunk) {
    let bytes = fs::read(dir().join(format!("{name}.luac"))).unwrap();
    let chunk = Chunk::read(&bytes).unwrap();
    (bytes, chunk)
}

#[test]
fn every_fixture_decompiles_to_its_golden() {
    let bless = std::env::var_os("LUA50_BLESS").is_some();
    for name in names() {
        let (_, c) = chunk(&name);
        let text = decompile(&c).unwrap_or_else(|e| panic!("{name}: {e}"));
        let golden = dir().join(format!("{name}.dec.lua"));
        if bless {
            fs::write(&golden, &text).unwrap();
        }
        let want = fs::read_to_string(&golden).unwrap_or_else(|_| panic!("{name}.dec.lua is missing"));
        assert_eq!(text, want.replace("\r\n", "\n"), "{name}");
    }
}

#[test]
fn recompiling_the_goldens_gives_the_chunks_back() {
    let Some(luac) = std::env::var_os("LUAC50") else {
        return;
    };
    let work = std::env::temp_dir().join(format!("lua50-decompile-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    for name in names() {
        let (bytes, _) = chunk(&name);
        let out = work.join(format!("{name}.luac"));
        let run = Command::new(&luac)
            .arg("-s")
            .arg("-o")
            .arg(&out)
            .arg(dir().join(format!("{name}.dec.lua")))
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(fs::read(&out).unwrap(), bytes, "{name}");
    }
    let _ = fs::remove_dir_all(&work);
}

#[test]
fn a_header_goes_first_unless_a_function_starts_on_the_first_line() {
    let (_, c) = chunk("globals");
    let text = decompile_with(&c, Some("OLUA Globals")).unwrap();
    assert!(text.starts_with("-- OLUA Globals\n"), "{text}");
    // The header takes the first line, so the functions must still start on the lines they did.
    let at = |text: &str| text.lines().position(|l| l.starts_with("function Describe")).unwrap();
    assert_eq!(at(&text), at(&decompile(&c).unwrap()));

    // `function f() end` on line one cannot take a header above it.
    let one_line = lua50_one_line_chunk();
    let text = decompile_with(&one_line, Some("GLUA Name")).unwrap();
    assert!(text.ends_with("-- GLUA Name\n"), "{text}");
    assert!(text.starts_with("function"), "{text}");
}

/// A chunk whose only function starts on line one: `function f() end` compiled by `luac`.
fn lua50_one_line_chunk() -> Chunk {
    let (_, mut c) = chunk("empty");
    // Build `function f() end` by hand from the closure fixture's shape: main holds one nested
    // function and stores it in the global `f`.
    c.main.constants = vec![Constant::Str("f".into())];
    let mut f = c.main.clone();
    f.constants.clear();
    f.line_defined = 1;
    f.code = vec![lua50::Instruction::abc(OpCode::Return, 0, 1, 0)];
    c.main.protos = vec![f];
    c.main.code = vec![
        lua50::Instruction::abx(OpCode::Closure, 0, 0),
        lua50::Instruction::abx(OpCode::SetGlobal, 0, 0),
        lua50::Instruction::abc(OpCode::Return, 0, 1, 0),
    ];
    c.main.max_stack = 2;
    c
}

#[test]
fn what_the_decompiler_cannot_read_is_an_error_with_a_place() {
    let (_, mut c) = chunk("globals");
    // A jump with no structure around it.
    c.main.code.insert(0, lua50::Instruction::asbx(OpCode::Jmp, 0, 3));
    let e = decompile(&c).unwrap_err();
    assert_eq!(e.function, "main");
    assert!(e.pc >= 1, "{e}");
    assert!(e.to_string().starts_with("main at "), "{e}");

    let (_, mut c) = chunk("globals");
    c.main.code.pop();
    assert!(decompile(&c).is_err());
}
