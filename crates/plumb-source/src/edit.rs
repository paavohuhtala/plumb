//! Field edits of TOML forms: one value set or removed and every other byte of the file kept,
//! so comments and layout survive. The IDE's forms and `plumb set` edit files this way.

use std::ops::Range;

use toml_edit::{DocumentMut, Item, Value};

use simantics_asm::forms::normalize_newlines;

use crate::diag::{Diagnostic, denormalized};

/// A replacement of part of a file's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    /// The byte range of the old text replaced.
    pub span: Range<usize>,
    pub text: String,
}

impl TextEdit {
    /// The smallest single replacement that turns `old` into `new`.
    pub fn between(old: &str, new: &str) -> Self {
        let mut start = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
        while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
            start -= 1;
        }
        let max_end = old.len().min(new.len()) - start;
        let mut end = old
            .bytes()
            .rev()
            .zip(new.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count()
            .min(max_end);
        while !old.is_char_boundary(old.len() - end) || !new.is_char_boundary(new.len() - end) {
            end -= 1;
        }
        Self {
            span: start..old.len() - end,
            text: new[start..new.len() - end].to_owned(),
        }
    }
}

impl TextEdit {
    pub fn apply(&self, text: &str) -> String {
        [&text[..self.span.start], &self.text, &text[self.span.end..]].concat()
    }
}

/// The edit of `text`, the TOML file at `file`, that sets the value at `key` (a TOML path such
/// as `price` or `interaction[2].flags`) to `value`, given as TOML (`120`, `"Lamp"`,
/// `["adults"]`), or removes it if `value` is `None`. A missing key is added at the end of its
/// table. A replaced value keeps its comment, an integer written in hex stays hex with at least
/// as many digits, and a file with CRLF line endings keeps them.
pub fn set_field(file: &str, text: &str, key: &str, value: Option<&str>) -> Result<TextEdit, Diagnostic> {
    let normalized = normalize_newlines(text);
    let mut doc: DocumentMut = normalized.parse().map_err(|e: toml_edit::TomlError| match e.span() {
        Some(span) => Diagnostic::in_toml(file, text, span, e.message().trim().replace('\n', "; ")),
        None => Diagnostic::file(file, e.message()),
    })?;
    let value = match value {
        Some(v) => Some(
            v.parse::<Value>()
                .map_err(|_| Diagnostic::file(file, format!("{v} is not a TOML value")))?,
        ),
        None => None,
    };
    let missing = || Diagnostic::file(file, format!("no {key} to edit"));

    let mut steps = path_steps(key).ok_or_else(|| Diagnostic::file(file, format!("{key} is not a key path")))?;
    let last = steps.pop().ok_or_else(missing)?;
    let mut item = doc.as_item_mut();
    for step in steps {
        item = match step {
            Step::Key(name) => item.get_mut(name),
            Step::Index(i) => item.get_mut(i),
        }
        .ok_or_else(missing)?;
    }
    match last {
        Step::Key(name) => {
            let table = item.as_table_like_mut().ok_or_else(missing)?;
            match (value, table.get_mut(name)) {
                (Some(new), Some(Item::Value(old))) => *old = replacement(old, new),
                (Some(new), None) => {
                    table.insert(name, Item::Value(new));
                }
                (Some(_), Some(_)) => {
                    return Err(Diagnostic::file(file, format!("{key} is a table; edit the keys in it")));
                }
                (None, Some(_)) => {
                    table.remove(name);
                }
                (None, None) => return Err(missing()),
            }
        }
        Step::Index(i) => {
            let array = item.as_array_mut().ok_or_else(missing)?;
            match value {
                Some(new) => {
                    let old = array.get_mut(i).ok_or_else(missing)?;
                    *old = replacement(old, new);
                }
                None if i < array.len() => {
                    array.remove(i);
                }
                None => return Err(missing()),
            }
        }
    }
    let edit = TextEdit::between(&normalized, &doc.to_string());
    let span = denormalized(text, edit.span.start)..denormalized(text, edit.span.end);
    let crlf = text.len() != normalized.len();
    Ok(TextEdit {
        span,
        text: if crlf {
            edit.text.replace('\n', "\r\n")
        } else {
            edit.text
        },
    })
}

/// `new` written where `old` was: with its comment and spacing, and in hex if `old` was.
fn replacement(old: &Value, mut new: Value) -> Value {
    if let (Value::Integer(o), Value::Integer(n)) = (old, &new)
        && let Some(digits) = o
            .as_repr()
            .and_then(|r| r.as_raw().as_str())
            .and_then(|r| r.strip_prefix("0x"))
        && *n.value() >= 0
        && let Ok(hex) = format!("0x{:0width$X}", n.value(), width = digits.len()).parse()
    {
        new = hex;
    }
    *new.decor_mut() = old.decor().clone();
    new
}

enum Step<'k> {
    Key(&'k str),
    Index(usize),
}

/// `interaction[2].flags` as its keys and indices.
fn path_steps(path: &str) -> Option<Vec<Step<'_>>> {
    let mut steps = Vec::new();
    for segment in path.split('.') {
        let (name, indices) = segment.split_once('[').unwrap_or((segment, ""));
        if name.is_empty() {
            return None;
        }
        steps.push(Step::Key(name));
        if !indices.is_empty() {
            for index in indices.strip_suffix(']')?.split("][") {
                steps.push(Step::Index(index.parse().ok()?));
            }
        }
    }
    Some(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TTAB: &str = "instance = 0x0081\nformat = 0x54\n\n[[interaction]]\naction = 0x1001  # Interaction - Greet\nflags = [\"adults\"]\n\n[[interaction]]\naction = 0x1002\n";

    #[test]
    fn sets_values_and_keeps_the_rest() {
        let set = |key, value| set_field("t.toml", TTAB, key, value).unwrap().apply(TTAB);
        assert_eq!(
            set("interaction[0].action", Some("4100")),
            TTAB.replace("0x1001", "0x1004")
        );
        assert_eq!(
            set("interaction[0].flags[0]", Some("\"teens\"")),
            TTAB.replace("\"adults\"", "\"teens\"")
        );
        assert_eq!(
            set("interaction[1].guard", Some("0x1003")),
            TTAB.replace("action = 0x1002\n", "action = 0x1002\nguard = 0x1003\n")
        );
        assert_eq!(set("format", None), TTAB.replace("format = 0x54\n", ""));
        let crlf = TTAB.replace('\n', "\r\n");
        assert_eq!(
            set_field("t.toml", &crlf, "format", Some("0x55")).unwrap().apply(&crlf),
            crlf.replace("0x54", "0x55")
        );
    }

    #[test]
    fn refuses_what_it_cant_place() {
        let err = |key, value| set_field("t.toml", TTAB, key, value).unwrap_err().message;
        assert!(err("interaction[5].action", Some("1")).contains("no interaction[5].action"));
        assert!(err("interaction", Some("1")).contains("table"));
        assert!(err("format", Some("not toml")).contains("not a TOML value"));
        assert!(err("nothing", None).contains("no nothing"));
    }

    #[test]
    fn text_edits_are_minimal() {
        let edit = TextEdit::between("price = 100\n", "price = 120\n");
        assert_eq!((edit.span, edit.text.as_str()), (9..10, "2"));
        let edit = TextEdit::between("a = \"é\"", "a = \"è\"");
        assert_eq!(&"a = \"é\""[edit.span], "é");
        assert_eq!(TextEdit::between("aa", "aaa").span, 2..2);
    }
}
