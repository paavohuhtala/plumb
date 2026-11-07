//! The parser's nesting limit: deep text is an error, not a stack overflow, on a thread as small
//! as the language server's.

use sima::parse::{MAX_NESTING, parse};

/// Parses `src` on a 2 MB thread, as `plumb lsp` does.
fn parse_small(src: String) -> Result<(), String> {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || parse(&src, Default::default()).map(|_| ()).map_err(|e| e.to_string()))
        .unwrap()
        .join()
        .unwrap()
}

fn function(body: &str) -> String {
    format!("#[bhav(0x1000)] fn f() -> bool {{ {body} true }}")
}

fn parens(n: usize) -> String {
    function(&format!(
        "if {}temp[0] == 1{} {{ temp[1] = 1; }}",
        "(".repeat(n),
        ")".repeat(n)
    ))
}

fn nots(n: usize) -> String {
    function(&format!("if {}(temp[0] == 1) {{ temp[1] = 1; }}", "!".repeat(n)))
}

fn blocks(n: usize) -> String {
    function(&format!(
        "{}temp[1] = 1;{}",
        "if temp[0] == 1 { ".repeat(n),
        " }".repeat(n)
    ))
}

#[test]
fn deep_text_is_an_error() {
    for (what, src) in [("parens", parens(5000)), ("nots", nots(5000)), ("blocks", blocks(5000))] {
        let e = parse_small(src).unwrap_err();
        assert!(
            e.contains(&format!("nested more than {MAX_NESTING} deep")),
            "{what}: {e}"
        );
    }
}

#[test]
fn nesting_up_to_the_limit_parses() {
    // The function body and the `if` block are levels too.
    let n = MAX_NESTING - 4;
    for (what, src) in [("parens", parens(n)), ("nots", nots(n)), ("blocks", blocks(n))] {
        parse_small(src).unwrap_or_else(|e| panic!("{what}: {e}"));
    }
}
