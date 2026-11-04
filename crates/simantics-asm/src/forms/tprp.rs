//! TPRP parameter and local labels as TOML. The format is specified in
//! `docs/formats/source-tree.md#tree-labels`; the layout in
//! `docs/formats/small-resources.md#tprp`.
//!
//! ```toml
//! version = 0x4C
//! params = ["Sim", "Target Object"]
//! locals = ["Count"]
//! ```

use std::fmt::Write as _;

use plumb_resources::Tprp;
use plumb_resources::tprp::{Labels, TprpBody};
use toml::{Table, Value};

use super::{
    FormError, Result, array, filename_fields, hex, hex_value, integer, no_more_keys, parse_hex, quote, string,
    take_filename,
};

/// The trailer words nearly every TPRP has (PJSE's "display code" 5, then 0).
const TRAILER: [u32; 2] = [5, 0];

/// The TOML form of a TPRP's bytes, or `None` if it is in the legacy layout or the form wouldn't
/// read back to the same bytes.
pub fn to_toml(data: &[u8]) -> Option<String> {
    let tprp = Tprp::parse(data).ok()?;
    let TprpBody::Labels(l) = &tprp.body else {
        return None;
    };
    let mut o = String::new();
    for field in filename_fields(&tprp.filename) {
        writeln!(o, "{field}").unwrap();
    }
    writeln!(o, "version = 0x{:X}", l.version).unwrap();
    writeln!(o, "params = {}", labels(&l.params)).unwrap();
    writeln!(o, "locals = {}", labels(&l.locals)).unwrap();
    if l.param_data.iter().any(|&b| b != 1) {
        let data: Vec<_> = l.param_data.iter().map(u8::to_string).collect();
        writeln!(o, "param_data = [{}]", data.join(", ")).unwrap();
    }
    if l.trailer != TRAILER {
        writeln!(o, "trailer = [{}, {}]", l.trailer[0], l.trailer[1]).unwrap();
    }
    if l.zero != 0 {
        writeln!(o, "zero = {}", l.zero).unwrap();
    }
    if l.reserved != 0 {
        writeln!(o, "reserved = {}", l.reserved).unwrap();
    }
    if !l.trailing.is_empty() {
        writeln!(o, "trailing = \"{}\"", hex(&l.trailing)).unwrap();
    }
    (from_toml(&o).ok()? == data).then_some(o)
}

fn labels(list: &[Vec<u8>]) -> String {
    let items: Vec<String> = list
        .iter()
        .map(|l| match std::str::from_utf8(l) {
            Ok(text) => quote(text),
            Err(_) => format!("{{ hex = \"{}\" }}", hex(l)),
        })
        .collect();
    format!("[{}]", items.join(", "))
}

/// Reads the TOML form back into the TPRP's bytes.
pub fn from_toml(text: &str) -> Result<Vec<u8>> {
    let table: Table = toml::from_str(&super::normalize_newlines(text)).map_err(|e| FormError::new(e.to_string()))?;
    from_table(table)
}

/// Like [`from_toml`], from parsed TOML.
pub fn from_table(mut t: Table) -> Result<Vec<u8>> {
    let filename = take_filename(&mut t)?;
    let word = |t: &mut Table, key: &str, default: u32| -> Result<u32> {
        match t.remove(key) {
            Some(v) => Ok(integer(&v, key, 0, u32::MAX as i64)? as u32),
            None => Ok(default),
        }
    };
    let version = match t.contains_key("version") {
        true => word(&mut t, "version", 0)?,
        false => return Err(FormError::new("needs `version`")),
    };
    let zero = word(&mut t, "zero", 0)?;
    let reserved = word(&mut t, "reserved", 0)?;
    let params = label_list(t.remove("params"), "params")?;
    let locals = label_list(t.remove("locals"), "locals")?;
    let param_data = match t.remove("param_data") {
        Some(v) => array(&v, "param_data")?
            .iter()
            .map(|b| integer(b, "param_data", 0, 255).map(|b| b as u8))
            .collect::<Result<Vec<_>>>()?,
        None => vec![1; params.len()],
    };
    if param_data.len() != params.len() {
        return Err(FormError::at("param_data", "param_data needs one number per parameter"));
    }
    let trailer = match t.remove("trailer") {
        Some(v) => match array(&v, "trailer")?.as_slice() {
            [a, b] => [
                integer(a, "trailer", 0, u32::MAX as i64)? as u32,
                integer(b, "trailer", 0, u32::MAX as i64)? as u32,
            ],
            _ => return Err(FormError::at("trailer", "trailer must be two numbers")),
        },
        None => TRAILER,
    };
    let trailing = match t.remove("trailing") {
        Some(h) => hex_value(&h, "trailing")?,
        None => Vec::new(),
    };
    no_more_keys(&t, "")?;
    let labels = Labels {
        version,
        zero,
        params,
        locals,
        reserved,
        param_data,
        trailer,
        trailing,
    };
    Ok(Tprp {
        filename,
        body: TprpBody::Labels(labels),
    }
    .to_bytes())
}

fn label_list(v: Option<Value>, what: &str) -> Result<Vec<Vec<u8>>> {
    let Some(v) = v else { return Ok(Vec::new()) };
    array(&v, what)?
        .iter()
        .map(|item| match item {
            Value::String(s) => Ok(s.as_bytes().to_vec()),
            Value::Table(t) if t.len() == 1 && t.contains_key("hex") => parse_hex(string(&t["hex"], what)?),
            _ => Err(FormError::at(
                what,
                format!("{what} holds strings or {{ hex = \"…\" }}"),
            )),
        })
        .map(|l| match l {
            Ok(l) if l.len() > 255 => Err(FormError::at(what, format!("{what}: labels are at most 255 bytes"))),
            l => l,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(params: &[&[u8]], data: Vec<u8>, trailer: [u32; 2]) -> Vec<u8> {
        Tprp {
            filename: [0; 64],
            body: TprpBody::Labels(Labels {
                version: 0x4C,
                zero: 0,
                params: params.iter().map(|p| p.to_vec()).collect(),
                locals: vec![b"Count".to_vec()],
                reserved: 0,
                param_data: data,
                trailer,
                trailing: vec![],
            }),
        }
        .to_bytes()
    }

    #[test]
    fn labels() {
        let data = bytes(&[b"Sim", b"Target Object"], vec![1, 1], TRAILER);
        assert_eq!(
            to_toml(&data).unwrap(),
            "version = 0x4C\nparams = [\"Sim\", \"Target Object\"]\nlocals = [\"Count\"]\n"
        );
    }

    #[test]
    fn odd_metadata_round_trips() {
        let data = bytes(&[b"\xFFx", b""], vec![0, 1], [1, 0]);
        let text = to_toml(&data).unwrap();
        assert!(
            text.contains("params = [{ hex = \"FF 78\" }, \"\"]") && text.contains("param_data = [0, 1]"),
            "{text}"
        );
        assert!(text.contains("trailer = [1, 0]"), "{text}");
    }

    #[test]
    fn rejects_bad_input() {
        assert!(from_toml("params = [\"a\"]").is_err());
        assert!(from_toml("version = 1\nparams = [\"a\"]\nparam_data = [1, 1]").is_err());
        assert!(from_toml("version = 1\nlabels = []").is_err());
    }
}
