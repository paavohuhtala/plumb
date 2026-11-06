//! Comments and blank lines survive a parse and print, in the places they were written.

use sima::print::Extras;
use simantics_asm::Context;

/// `src` parsed and printed as a formatter prints it.
fn formatted(src: &str) -> String {
    let f = sima::parse::parse(src, Default::default()).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let extras = Extras {
        without_notes: true,
        ..Default::default()
    };
    sima::print::file_with(&f, Context::empty(), &extras)
}

const FORMATTED: &str = r#"// The tree's purpose.
#[bhav(0x1001)]  // after the header
fn tuned(me, x: i16) -> bool {  // after the brace
    // Before the first statement.
    temp[0] = 1;  // after it

    /* A block comment
       of two lines. */
    if x == 2 {  // on the if
        temp[1] = 2;
        // Before the else's end.
    } else {
        temp[1] = 3;
    }  // after the if
    match x {
        // The first arm.
        1 => {
            temp[2] = 1;
        }  // after the arm
        // The rest.
        _ => {
            temp[2] = 0;
        }
    }
    // Before the tail.
    temp[0] == 1  // on the tail
    // Before the end.
}  // after the function

// Between functions.
#[bhav]
fn other() -> bool {
    true
}
// The end.
"#;

#[test]
fn formatted_text_prints_as_it_is() {
    assert_eq!(formatted(FORMATTED), FORMATTED);
}

#[test]
fn comments_move_to_the_nearest_statement() {
    let src = r#"#[bhav]
fn f(x: i16) -> bool {
    if x == 1 && // inside the condition
        x == 2 {


        temp[0] = 1;
    }
    temp[1] = 2; temp[2] = 3; // after the second
    true
}"#;
    let want = r#"#[bhav]
fn f(x: i16) -> bool {
    // inside the condition
    if x == 1 && x == 2 {
        temp[0] = 1;
    }
    temp[1] = 2;
    temp[2] = 3;  // after the second
    true
}
"#;
    let once = formatted(src);
    assert_eq!(once, want);
    assert_eq!(formatted(&once), once);
}

#[test]
fn comments_after_pieces_of_a_condition_stay_on_their_lines() {
    let src = r#"#[bhav]
fn f(x: i16) -> bool {
    if x == 1  // the first
        || x == 2 && x == 3  // the second
    {
        temp[0] = 1;
    }
    assert x == 4  // only
        && x == 5;
    true
}
"#;
    assert_eq!(formatted(src), src);
}

#[test]
fn an_else_with_comments_keeps_its_braces() {
    let src = r#"#[bhav]
fn f(x: i16) -> bool {
    if x == 1 {
        temp[0] = 1;
    } else {
        // Only when it isn't.
        if x == 2 {
            temp[0] = 2;
        }
    }
    true
}
"#;
    assert_eq!(formatted(src), src);
}

#[test]
fn comments_are_no_part_of_the_tree() {
    let a = sima::parse::parse(FORMATTED, Default::default()).unwrap();
    let b = sima::parse::parse(&FORMATTED.replace("//", "// changed:"), Default::default()).unwrap();
    assert_eq!(a, b);
}
