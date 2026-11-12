//! Round trips, stripping, listings and error cases over the committed `luac50` fixtures.

use std::fs;
use std::path::PathBuf;

use lua50::{Chunk, Constant, ErrorKind, HEADER, Instruction, LuaStr, OpCode, Proto, listing};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Every committed chunk with its file name.
fn fixtures() -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<_> = fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "luac"))
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read(&p).unwrap(),
            )
        })
        .collect();
    out.sort();
    out
}

fn fixture(name: &str) -> Vec<u8> {
    fs::read(dir().join(name)).unwrap()
}

#[test]
fn every_fixture_round_trips() {
    let all = fixtures();
    assert!(all.len() >= 20, "{} fixtures", all.len());
    for (name, bytes) in all {
        let chunk = Chunk::read(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(chunk.write(), bytes, "{name}");
        assert!(!listing(&chunk).is_empty(), "{name}");
    }
}

#[test]
fn stripping_the_full_chunk_gives_the_stripped_chunk() {
    for (name, bytes) in fixtures() {
        let Some(base) = name.strip_suffix(".full.luac") else {
            continue;
        };
        let mut chunk = Chunk::read(&bytes).unwrap();
        let mut has_debug = false;
        chunk.main.visit(&mut |p| has_debug |= p.has_debug_info());
        chunk.strip();
        assert_eq!(chunk.write(), fixture(&format!("{base}.luac")), "{base}");
        if base != "empty" {
            assert!(has_debug, "{base} carries debug info");
        }
    }
}

#[test]
fn stripped_chunks_carry_no_debug_info() {
    for (name, bytes) in fixtures() {
        if name.ends_with(".full.luac") {
            continue;
        }
        let chunk = Chunk::read(&bytes).unwrap();
        assert_eq!(chunk.main.source.as_ref().unwrap().as_bytes(), b"=(none)", "{name}");
        chunk.main.visit(&mut |p| {
            assert!(!p.has_debug_info(), "{name}");
            if !std::ptr::eq(p, &chunk.main) {
                assert!(p.source.is_none(), "{name}");
            }
        });
    }
}

#[test]
fn fixtures_cover_the_features_they_name() {
    fn nest(p: &Proto) -> usize {
        1 + p.protos.iter().map(nest).max().unwrap_or(0)
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut max_constants = 0;
    let mut depth = 0;
    for (name, bytes) in fixtures() {
        if name.ends_with(".full.luac") {
            continue;
        }
        let chunk = Chunk::read(&bytes).unwrap();
        depth = depth.max(nest(&chunk.main));
        chunk.main.visit(&mut |p| {
            max_constants = max_constants.max(p.constants.len());
            for i in &p.code {
                seen.insert(i.op().unwrap());
            }
        });
    }
    assert!(max_constants > 262);
    assert!(depth >= 4);
    for op in OpCode::ALL {
        assert!(seen.contains(op), "no fixture uses {op}");
    }
}

#[test]
fn listing_of_an_empty_chunk() {
    let chunk = Chunk::read(&fixture("empty.luac")).unwrap();
    assert_eq!(
        listing(&chunk),
        "\
function main (params 0, slots 2, upvalues 0)
code
          1  RETURN    0 1           ; 0 values
"
    );
}

#[test]
fn listing_of_operators() {
    let chunk = Chunk::read(&fixture("operators.luac")).unwrap();
    assert_eq!(
        listing(&chunk),
        "\
function main (params 0, slots 7, upvalues 0)
constants
  K0  3
  K1  2
  K2  4
  K3  1
  K4  \"a\"
  K5  \"b\"
  K6  \"c\"
  K7  0.5
code
          1  LOADK     0 0           ; K0 3
          2  POW       1 0 251       ; R0 ^ K1 2
          3  UNM       2 0
          4  MUL       2 2 252       ; R2 * K2 4
          5  DIV       2 2 251       ; R2 / K1 2
          6  ADD       1 1 2         ; R1 + R2
          7  SUB       1 1 253       ; R1 - K3 1
          8  LOADK     2 4           ; K4 \"a\"
          9  MOVE      3 0
         10  LOADK     4 5           ; K5 \"b\"
         11  MOVE      5 1
         12  LOADK     6 6           ; K6 \"c\"
         13  CONCAT    2 2 6         ; R2..R6
         14  MOVE      3 2
         15  POW       4 1 257       ; R1 ^ K7 0.5
         16  RETURN    3 3           ; 2 values
         17  RETURN    0 1           ; 0 values
"
    );
}

#[test]
fn listing_marks_jump_targets_and_captures() {
    let text = listing(&Chunk::read(&fixture("closures.luac")).unwrap());
    assert!(text.contains("\nL9:       9  MUL"), "{text}");
    assert!(text.contains("FORLOOP   1 -7          ; to 9"), "{text}");
    assert!(
        text.contains("MOVE      0 4           ; captures R4 as upvalue 1"),
        "{text}"
    );
    assert!(
        text.contains("GETUPVAL  0 0           ; captures upvalue 0 as upvalue 0"),
        "{text}"
    );
    assert!(
        text.contains("function main.0.0.0 (params 0, slots 2, upvalues 1, line 6)"),
        "{text}"
    );
}

#[test]
fn listing_of_a_full_chunk_shows_debug_info() {
    let text = listing(&Chunk::read(&fixture("branches.full.luac")).unwrap());
    assert!(text.contains("source \"@branches.lua\""));
    assert!(text.contains("locals\n  x  9..22\n"));
    assert!(
        text.contains("  [12]   CLOSURE   0 0           ; function main.0\n"),
        "{text}"
    );
    assert!(text.contains("skips to 19 if R1 == K4 nil"));
    assert!(text.contains("skips to 22 unless R0 == K6 \"less\""));
}

#[test]
fn listing_of_set_list_ranges() {
    let text = listing(&Chunk::read(&fixture("constructors.luac")).unwrap());
    for want in [
        "SETLIST   0 31          ; R0[1..32]",
        "SETLIST   0 63          ; R0[33..64]",
        "R0[65..70]",
        "R2[1..top]",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
}

#[test]
fn invalid_opcodes_survive() {
    let mut chunk = tiny();
    chunk.main.code.push(Instruction(0xFFFF_FFFF));
    let bytes = chunk.write();
    let again = Chunk::read(&bytes).unwrap();
    assert_eq!(again, chunk);
    assert!(listing(&again).contains(".word     0xFFFFFFFF  ; invalid opcode 63"));
}

fn tiny() -> Chunk {
    Chunk::read(&fixture("empty.luac")).unwrap()
}

#[test]
fn number_constants_keep_their_bits() {
    let mut chunk = tiny();
    let weird = [
        f64::from_bits(0x7FF8_0000_DEAD_BEEF),
        -0.0,
        f64::INFINITY,
        5e-324,
        f64::MAX,
    ];
    chunk.main.constants = weird.iter().map(|&n| Constant::Number(n)).collect();
    let bytes = chunk.write();
    let again = Chunk::read(&bytes).unwrap();
    assert_eq!(again, chunk);
    assert_eq!(again.write(), bytes);
    let Constant::Number(n) = again.main.constants[0] else {
        panic!()
    };
    assert_eq!(n.to_bits(), 0x7FF8_0000_DEAD_BEEF);
}

#[test]
fn absent_and_empty_strings_stay_distinct() {
    let mut chunk = tiny();
    chunk.main.source = None;
    chunk.main.constants = vec![Constant::Str(LuaStr(vec![])), Constant::Nil];
    chunk.main.upvalue_names = vec![None, Some(LuaStr(vec![])), Some(LuaStr(b"a\0b".to_vec()))];
    let bytes = chunk.write();
    let again = Chunk::read(&bytes).unwrap();
    assert_eq!(again, chunk);
    assert_eq!(again.write(), bytes);
}

#[test]
fn every_truncation_is_an_error() {
    for name in ["closures.full.luac", "operators.luac", "empty.luac"] {
        let bytes = fixture(name);
        for cut in 0..bytes.len() {
            let err = Chunk::read(&bytes[..cut]).expect_err(&format!("{name} cut at {cut}"));
            assert_eq!(err.kind, ErrorKind::Truncated, "{name} cut at {cut}");
            assert!(err.offset <= cut, "{name} cut at {cut}: {err}");
        }
    }
}

#[test]
fn bad_headers_are_rejected_where_they_differ() {
    let bytes = fixture("empty.luac");
    for at in 0..HEADER.len() {
        let mut bad = bytes.clone();
        bad[at] ^= 0x40;
        let err = Chunk::read(&bad).unwrap_err();
        assert_eq!((err.kind, err.offset), (ErrorKind::BadHeader, at));
    }
    assert_eq!(Chunk::read(b"not lua").unwrap_err().kind, ErrorKind::BadHeader);
    assert_eq!(Chunk::read(&[]).unwrap_err().kind, ErrorKind::Truncated);
}

#[test]
fn malformed_functions_are_rejected() {
    let mut chunk = tiny();
    chunk.main.code.clear();
    chunk.main.constants = vec![Constant::Nil];
    let bytes = chunk.write();
    // With no code, the tag is followed by the nested count and the code count.
    let tag = bytes.len() - 9;
    assert_eq!(bytes[tag], 0);

    let mut bad = bytes.clone();
    bad[tag] = 1;
    let err = Chunk::read(&bad).unwrap_err();
    assert_eq!((err.kind, err.offset), (ErrorKind::BadConstantTag(1), tag));

    let mut bad = bytes.clone();
    bad.push(0);
    let err = Chunk::read(&bad).unwrap_err();
    assert_eq!((err.kind, err.offset), (ErrorKind::TrailingBytes, bytes.len()));

    let mut bad = bytes.clone();
    let count = tag - 4;
    bad[count..count + 4].copy_from_slice(&(-1i32).to_le_bytes());
    let err = Chunk::read(&bad).unwrap_err();
    assert_eq!((err.kind, err.offset), (ErrorKind::NegativeCount, count));

    // A count the remaining bytes cannot hold fails without allocating for it.
    let mut bad = bytes.clone();
    bad[count..count + 4].copy_from_slice(&i32::MAX.to_le_bytes());
    assert_eq!(Chunk::read(&bad).unwrap_err().kind, ErrorKind::Truncated);

    // The vararg byte follows the source (12 bytes), line defined (4), upvalues and params.
    let mut bad = bytes.clone();
    bad[22 + 12 + 4 + 2] = 2;
    assert_eq!(Chunk::read(&bad).unwrap_err().kind, ErrorKind::BadVararg(2));

    // The source's last byte must be NUL.
    let mut bad = bytes.clone();
    bad[22 + 4 + 7] = b'x';
    assert_eq!(Chunk::read(&bad).unwrap_err().kind, ErrorKind::StringWithoutNul);

    // A string constant needs a length.
    chunk.main.constants = vec![Constant::Str(LuaStr::default())];
    let mut bad = chunk.write();
    let at = bad.len() - 13; // length, NUL, nested count, code count
    bad[at..at + 4].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(Chunk::read(&bad).unwrap_err().kind, ErrorKind::NullStringConstant);
}

#[test]
fn deep_nesting_is_an_error() {
    let mut chunk = tiny();
    let mut p = chunk.main.clone();
    for _ in 0..250 {
        let mut parent = chunk.main.clone();
        parent.protos.push(p);
        p = parent;
    }
    chunk.main = p;
    assert_eq!(Chunk::read(&chunk.write()).unwrap_err().kind, ErrorKind::TooDeep);
}
