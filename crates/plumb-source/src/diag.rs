//! Problems in a source tree's files, with where in the file they are, for the CLI to print and
//! the IDE to underline.

use std::fmt;
use std::ops::Range;

/// A problem in one file of a source tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// The file's path in the tree.
    pub file: String,
    /// Where in the file, if the problem has a place.
    pub at: Option<Location>,
    pub message: String,
}

/// A place in a file: a byte range and the line and column it starts at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub span: Range<usize>,
    /// 1-based.
    pub line: usize,
    /// 1-based, in characters.
    pub column: usize,
}

impl Location {
    /// The location of `span` in `text`. A span past the end, or inside a character, is moved to
    /// the nearest character boundary before it.
    pub fn new(text: &str, span: Range<usize>) -> Self {
        let floor = |mut i: usize| {
            i = i.min(text.len());
            while !text.is_char_boundary(i) {
                i -= 1;
            }
            i
        };
        let (start, end) = (floor(span.start), floor(span.end.max(span.start)));
        let before = &text[..start];
        let line_start = before.rfind('\n').map_or(0, |n| n + 1);
        Self {
            span: start..end,
            line: before.matches('\n').count() + 1,
            column: before[line_start..].chars().count() + 1,
        }
    }
}

impl Diagnostic {
    /// A problem with the file as a whole.
    pub fn file(file: &str, message: impl fmt::Display) -> Self {
        Self {
            file: file.to_owned(),
            at: None,
            message: message.to_string(),
        }
    }

    /// A problem at `span` of the file's `text`.
    pub fn at(file: &str, text: &str, span: Range<usize>, message: impl fmt::Display) -> Self {
        Self {
            file: file.to_owned(),
            at: Some(Location::new(text, span)),
            message: message.to_string(),
        }
    }

    /// A TOML syntax or type error in `text`, which was parsed after [`simantics_asm::forms::normalize_newlines`].
    pub(crate) fn toml(file: &str, text: &str, e: &toml::de::Error) -> Self {
        let message = e.message().trim().replace('\n', "; ");
        match e.span() {
            Some(span) => Self::in_toml(file, text, span, message),
            None => Self::file(file, message),
        }
    }

    /// A problem at `span` of `text` with its CRLFs turned into LFs, as TOML is parsed.
    pub(crate) fn in_toml(file: &str, text: &str, span: Range<usize>, message: impl fmt::Display) -> Self {
        let span = denormalized(text, span.start)..denormalized(text, span.end);
        Self::at(file, text, span, message)
    }

    /// A problem at the item `key` (`interaction[2].guard`) of the TOML `text`, or with the
    /// file as a whole if the item isn't there.
    pub fn at_key(file: &str, text: &str, key: &str, message: impl fmt::Display) -> Self {
        let normalized = simantics_asm::forms::normalize_newlines(text);
        match key_span(&normalized, key) {
            Some(span) => Self::in_toml(file, text, span, message),
            None => Self::file(file, message),
        }
    }

    /// A TOML form's error, at its key in `text` if it names one that is there.
    pub(crate) fn form(file: &str, text: &str, e: &simantics_asm::forms::FormError) -> Self {
        let normalized = simantics_asm::forms::normalize_newlines(text);
        match e.key.as_deref().and_then(|key| key_span(&normalized, key)) {
            Some(span) => Self::in_toml(file, text, span, &e.message),
            None => Self::file(file, &e.message),
        }
    }

    /// An assembler error in `text`.
    pub(crate) fn asm(file: &str, text: &str, e: &simantics_asm::AsmError) -> Self {
        Self::at(file, text, e.offset..e.offset, &e.message)
    }
}

/// Where in the TOML `text` the item at `path` (`interaction[2].flags`) is, or else the
/// innermost item on the way to it that is there: a key that isn't there is usually the problem.
fn key_span(text: &str, path: &str) -> Option<Range<usize>> {
    let doc = toml_edit::ImDocument::parse(text).ok()?;
    let mut item = doc.as_item();
    let mut span = None;
    for segment in path.split('.') {
        let (name, indices) = segment.split_once('[').unwrap_or((segment, ""));
        let indices = indices
            .split('[')
            .filter_map(|i| i.trim_end_matches(']').parse::<usize>().ok());
        let steps = std::iter::once(None).chain(indices.map(Some));
        for step in steps {
            let next = match step {
                None => item.get(name),
                Some(index) => item.get(index),
            };
            let Some(next) = next else { return span };
            item = next;
            span = item.span().or(span);
        }
    }
    span
}

/// The offset in `text` of `offset` in `text` with its CRLFs turned into LFs.
pub(crate) fn denormalized(text: &str, offset: usize) -> usize {
    let mut normalized = 0;
    for (i, b) in text.bytes().enumerate() {
        if normalized == offset {
            return i;
        }
        if !(b == b'\r' && text.as_bytes().get(i + 1) == Some(&b'\n')) {
            normalized += 1;
        }
    }
    text.len()
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.at {
            Some(at) => write!(f, "{}:{}:{}: {}", self.file, at.line, at.column, self.message),
            None => write!(f, "{}: {}", self.file, self.message),
        }
    }
}

impl std::error::Error for Diagnostic {}

/// Every problem found in a tree, in file order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostics(pub Vec<Diagnostic>);

impl fmt::Display for Diagnostics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, d) in self.0.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{d}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Diagnostics {}

impl From<Diagnostic> for Diagnostics {
    fn from(d: Diagnostic) -> Self {
        Self(vec![d])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations() {
        let text = "a = 1\nbé = x\n";
        let at = Location::new(text, 10..11);
        assert_eq!((at.line, at.column), (2, 4), "the `=` after `bé `");
        assert_eq!(Location::new(text, 8..9).span, 7..9, "from inside é");
        assert_eq!(Location::new(text, 99..99).span, text.len()..text.len());
    }

    #[test]
    fn toml_errors_point_into_crlf_text() {
        let text = "a = 1\r\nb = \r\n";
        let e = toml::from_str::<toml::Table>(&simantics_asm::forms::normalize_newlines(text)).unwrap_err();
        let d = Diagnostic::toml("x.toml", text, &e);
        let at = d.at.clone().unwrap();
        assert_eq!(at.line, 2, "{d}");
        assert!(text[at.span.start..].starts_with(['\r', '\n']), "{:?}", at.span);
    }

    #[test]
    fn key_spans() {
        let text = "a = { b = [1, 22] }\n[[i]]\nx = 1\n[[i]]\ny = \"z\"\n";
        let at = |path| key_span(text, path).map(|s| &text[s]);
        assert_eq!(at("a.b[1]"), Some("22"));
        assert_eq!(at("i[1].y"), Some("\"z\""));
        assert_eq!(at("a.c"), at("a"), "a missing key is shown at its table");
        assert_eq!(at("q"), None);
    }
}
