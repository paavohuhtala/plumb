//! Character-level scanner shared by the assembler's parsers. Whitespace and `//` comments
//! are skipped before every token, so the syntax is free-form apart from a few tokens that
//! must touch the previous one (node versions like `.v1`).

use crate::asm::AsmError;
use crate::symbols::{Context, Frame, Symbols};

pub struct Cursor<'a> {
    src: &'a str,
    pos: usize,
    /// The last run of space and comments skipped: where it started and ended.
    skipped: (usize, usize),
    /// Names the source may use besides the fixed ones.
    pub symbols: Symbols,
    /// Parameter and local names of the block being read.
    pub frame: Frame,
    /// Names that stand for `stack` where they are in scope, such as a loop's object.
    pub aliases: Vec<String>,
}

/// The most digits [`Cursor::scaled`] reads, so the whole and fractional parts fit an `i64`.
const MAX_DECIMAL_DIGITS: usize = 18;

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

impl<'a> Cursor<'a> {
    pub fn new(src: &'a str) -> Self {
        Self {
            src,
            pos: 0,
            skipped: (0, 0),
            symbols: Symbols::new(),
            frame: Frame::new(),
            aliases: Vec::new(),
        }
    }

    pub fn context(&self) -> Context<'_> {
        Context {
            symbols: &self.symbols,
            frame: &self.frame,
        }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn set_pos(&mut self, pos: usize) {
        self.pos = pos;
    }

    /// The position after the last character read that isn't space or a comment: where a
    /// span ends.
    pub fn end(&self) -> usize {
        let before = if self.pos == self.skipped.1 {
            self.skipped.0
        } else {
            self.pos
        };
        self.src[..before].trim_end().len()
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    pub fn skip_ws(&mut self) {
        let start = self.pos;
        loop {
            let rest = self.rest();
            let trimmed = rest.trim_start();
            self.pos += rest.len() - trimmed.len();
            if trimmed.starts_with("//") {
                self.pos += trimmed.find('\n').unwrap_or(trimmed.len());
            } else {
                break;
            }
        }
        if self.pos != start {
            self.skipped = (start, self.pos);
        }
    }

    pub fn at_end(&mut self) -> bool {
        self.skip_ws();
        self.pos == self.src.len()
    }

    pub fn peek(&mut self) -> Option<char> {
        self.skip_ws();
        self.rest().chars().next()
    }

    /// Consumes `token` if the input continues with it.
    pub fn eat(&mut self, token: &str) -> bool {
        self.skip_ws();
        self.eat_here(token)
    }

    /// Like [`Cursor::eat`], without skipping whitespace first.
    pub fn eat_here(&mut self, token: &str) -> bool {
        if self.rest().starts_with(token) {
            self.pos += token.len();
            true
        } else {
            false
        }
    }

    pub fn expect(&mut self, token: &str) -> Result<(), AsmError> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(self.error(format!("expected `{token}`")))
        }
    }

    pub fn peek_ident(&mut self) -> Option<&'a str> {
        self.skip_ws();
        let rest = self.rest();
        let first = rest.chars().next().filter(|c| c.is_ascii_alphabetic() || *c == '_')?;
        let len = rest[first.len_utf8()..]
            .find(|c: char| !is_ident_char(c))
            .map_or(rest.len(), |n| n + first.len_utf8());
        Some(&rest[..len])
    }

    pub fn ident(&mut self) -> Option<&'a str> {
        let ident = self.peek_ident()?;
        self.pos += ident.len();
        Some(ident)
    }

    /// Consumes the identifier `keyword` (not a prefix of a longer identifier).
    pub fn eat_keyword(&mut self, keyword: &str) -> bool {
        if self.peek_ident() == Some(keyword) {
            self.pos += keyword.len();
            true
        } else {
            false
        }
    }

    pub fn expect_keyword(&mut self, keyword: &str) -> Result<(), AsmError> {
        if self.eat_keyword(keyword) {
            Ok(())
        } else {
            Err(self.error(format!("expected `{keyword}`")))
        }
    }

    /// A decimal or `0x` hexadecimal integer, optionally negative.
    pub fn int(&mut self) -> Result<i64, AsmError> {
        self.skip_ws();
        let start = self.pos;
        let negative = self.eat_here("-");
        let (radix, digits_start) = if self.eat_here("0x") || self.eat_here("0X") {
            (16, self.pos)
        } else {
            (10, self.pos)
        };
        let len = self
            .rest()
            .find(|c: char| !c.is_digit(radix))
            .unwrap_or(self.rest().len());
        let digits = &self.src[digits_start..digits_start + len];
        self.pos += len;
        let value = i64::from_str_radix(digits, radix).map_err(|_| self.error_at(start, "expected a number"))?;
        Ok(if negative { -value } else { value })
    }

    /// A decimal like `-1`, `0.5` or `1.25`, times `den`; it must come out whole.
    pub fn scaled(&mut self, den: i64) -> Result<i64, AsmError> {
        self.skip_ws();
        let start = self.pos;
        let negative = self.eat_here("-");
        let len = self
            .rest()
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(self.rest().len());
        let text = &self.src[self.pos..self.pos + len];
        self.pos += len;
        let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
        let bad = || self.error_at(start, format!("expected a multiple of 1/{den}"));
        if whole.len() + frac.len() > MAX_DECIMAL_DIGITS {
            return Err(self.error_at(start, format!("a decimal has at most {MAX_DECIMAL_DIGITS} digits")));
        }
        if !frac.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        let out_of_range = || self.error_at(start, "number out of range");
        // At most 18 digits fit an i64, so only the products by `den` can overflow.
        let whole: i64 = whole.parse().map_err(|_| bad())?;
        let numer: i64 = if frac.is_empty() {
            0
        } else {
            frac.parse().map_err(|_| bad())?
        };
        let scale = 10i64.pow(frac.len() as u32);
        let numer = numer.checked_mul(den).ok_or_else(out_of_range)?;
        if numer % scale != 0 {
            return Err(bad());
        }
        let value = whole
            .checked_mul(den)
            .and_then(|v| v.checked_add(numer / scale))
            .ok_or_else(out_of_range)?;
        Ok(if negative { -value } else { value })
    }

    pub fn int_in(&mut self, min: i64, max: i64) -> Result<i64, AsmError> {
        let start = {
            self.skip_ws();
            self.pos
        };
        let value = self.int()?;
        if (min..=max).contains(&value) {
            Ok(value)
        } else {
            Err(self.error_at(start, format!("{value} is outside {min}..={max}")))
        }
    }

    pub fn u8(&mut self) -> Result<u8, AsmError> {
        Ok(self.int_in(0, 0xFF)? as u8)
    }

    pub fn u16(&mut self) -> Result<u16, AsmError> {
        Ok(self.int_in(0, 0xFFFF)? as u16)
    }

    pub fn u32(&mut self) -> Result<u32, AsmError> {
        Ok(self.int_in(0, 0xFFFF_FFFF)? as u32)
    }

    /// A 16-bit word written either signed or unsigned.
    pub fn word(&mut self) -> Result<u16, AsmError> {
        Ok(self.int_in(-0x8000, 0xFFFF)? as u16)
    }

    /// A quoted string: printable ASCII, `\"`, `\\` and `\xNN` escapes for any other byte.
    pub fn string(&mut self) -> Result<Vec<u8>, AsmError> {
        self.expect("\"")?;
        let mut out = Vec::new();
        loop {
            let Some(c) = self.rest().chars().next() else {
                return Err(self.error("unterminated string"));
            };
            self.pos += c.len_utf8();
            match c {
                '"' => return Ok(out),
                '\\' => {
                    if self.eat_here("\\") {
                        out.push(b'\\');
                    } else if self.eat_here("\"") {
                        out.push(b'"');
                    } else if self.eat_here("x") {
                        let hex = self
                            .rest()
                            .get(..2)
                            .ok_or_else(|| self.error("expected two hex digits"))?;
                        let byte = u8::from_str_radix(hex, 16).map_err(|_| self.error("expected two hex digits"))?;
                        self.pos += 2;
                        out.push(byte);
                    } else {
                        return Err(self.error("unknown escape; use \\\\, \\\" or \\xNN"));
                    }
                }
                c if c.is_ascii() && !c.is_ascii_control() => out.push(c as u8),
                _ => return Err(self.error_at(self.pos - c.len_utf8(), "non-ASCII character; use \\xNN")),
            }
        }
    }

    /// `[` two-digit hex bytes `]`.
    pub fn bytes(&mut self) -> Result<Vec<u8>, AsmError> {
        self.expect("[")?;
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            if self.eat_here("]") {
                return Ok(out);
            }
            let byte = self
                .rest()
                .get(..2)
                .filter(|_| !self.rest()[2..].starts_with(|c: char| c.is_ascii_hexdigit()))
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| self.error("expected a two-digit hex byte or `]`"))?;
            self.pos += 2;
            out.push(byte);
        }
    }

    pub fn error(&self, message: impl Into<String>) -> AsmError {
        self.error_at(self.pos, message)
    }

    pub fn error_at(&self, pos: usize, message: impl Into<String>) -> AsmError {
        let before = &self.src[..pos];
        let line = before.matches('\n').count() + 1;
        let column = before.rfind('\n').map_or(before.len(), |n| before.len() - n - 1) + 1;
        AsmError {
            offset: pos,
            line,
            column,
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scaled(text: &str, den: i64) -> Result<i64, String> {
        Cursor::new(text).scaled(den).map_err(|e| e.message)
    }

    #[test]
    fn scaled_decimals() {
        assert_eq!(scaled("-1", 4), Ok(-4));
        assert_eq!(scaled("0.5", 2), Ok(1));
        assert_eq!(scaled("1.25", 4), Ok(5));
        assert_eq!(scaled("3.", 10), Ok(30));
        assert_eq!(scaled("0.00000000000000001", 100_000_000_000_000_000), Ok(1));
        assert_eq!(scaled("0.3", 4), Err("expected a multiple of 1/4".to_owned()));
        assert_eq!(scaled("1.2.5", 4), Err("expected a multiple of 1/4".to_owned()));
        assert_eq!(scaled(".5", 2), Err("expected a multiple of 1/2".to_owned()));
    }

    #[test]
    fn scaled_overflow_is_an_error() {
        let too_long = Err(format!("a decimal has at most {MAX_DECIMAL_DIGITS} digits"));
        assert_eq!(scaled("1234567890123456789", 1), too_long);
        assert_eq!(scaled("0.1234567890123456789", 1), too_long);
        assert_eq!(scaled(&format!("1.{}", "5".repeat(40)), 2), too_long);
        assert_eq!(scaled(&"9".repeat(40), 1), too_long);
        let out_of_range = Err("number out of range".to_owned());
        assert_eq!(scaled("999999999999999999", 100), out_of_range);
        assert_eq!(scaled("-999999999999999999", 100), out_of_range);
        assert_eq!(scaled("0.99999999999999999", 1000), out_of_range);
        assert_eq!(scaled("92233720368547758", 1000), out_of_range);
        assert_eq!(scaled("92233720368547758", 100), Ok(9_223_372_036_854_775_800));
    }
}
