//! TTAB interaction tables as TOML. The format is specified in
//! `docs/formats/source-tree.md#interaction-tables`; the fields follow `docs/formats/ttab.md`.
//!
//! ```toml
//! name = "Pie Menu"
//! format = 0x54
//! table_name = "Interactions"
//!
//! [[interaction]]  # 0: Change Aspiration
//! action = 0x1007  # Interaction - Aspiration Change
//! guard = 0x1008   # Interaction - Aspiration Change - Test
//! string = 0
//! flags = ["visitor", "adults", "teens"]
//! attenuation = "moderate"
//! autonomy = 50
//! human.adult = { count = 16, fun = { min = 45, delta = 25, type = 35 } }
//! ```

use std::fmt::Write as _;

use plumb_resources::Ttab;
use plumb_resources::ttab::{Interaction, MotiveEntry, Motives, TableName, TtabBody, fixed_group_count};
use toml::{Table, Value};

use super::{
    FormError, Result, array, filename_fields, hex, hex_value, integer, no_more_keys, string, take_filename, take_text,
    text_field,
};

/// The game's labels for the flag bits (Edith's TTAB export; [research](../../../../docs/research/r3-ttab-flags.md)).
/// Bits 3 and 5 have no label: PJSE's "consecutive" has no reader, and the game's use of bit 5,
/// set on the receiving halves of socials, is not found.
const FLAGS: [&str; 16] = [
    "visitor",
    "can_join",
    "run_immediately",
    "bit_3",
    "children",
    "two_way",
    "adults",
    "debug_only",
    "auto_first_select",
    "toddlers",
    "elders",
    "teens",
    "adult_big_dogs",
    "adult_cats",
    "allow_subqueue",
    "subqueue",
];

/// Formats 0x44 to 0x51 store bits 4 and 6 inverted; the game flips them on load.
const OLD_FLAGS: [&str; 16] = [
    "visitor",
    "can_join",
    "run_immediately",
    "bit_3",
    "not_children",
    "two_way",
    "not_adults",
    "debug_only",
    "auto_first_select",
    "toddlers",
    "elders",
    "teens",
    "adult_big_dogs",
    "adult_cats",
    "allow_subqueue",
    "subqueue",
];

const FLAGS2: [&str; 16] = [
    "babies",
    "parental_control",
    "affects_ownership",
    "reset_motive_decay",
    "allow_on_self",
    "override_disable",
    "custom_icon",
    "preferred_by_furious",
    "puppies",
    "kittens",
    "elder_big_dogs",
    "elder_cats",
    "adult_small_dogs",
    "elder_small_dogs",
    "bit_14",
    "bit_15",
];

const ATTENUATIONS: [&str; 5] = ["custom", "none", "low", "moderate", "high"];

/// Motive names by index (PJSE's labels from STR# 0x86).
const MOTIVES: [&str; 16] = [
    "shopping",
    "scratch_chew",
    "motive_2",
    "mood",
    "mood_memory",
    "energy",
    "comfort",
    "hunger",
    "hygiene",
    "bladder",
    "motive_10",
    "sleep_state",
    "motive_12",
    "environment",
    "social",
    "fun",
];

const HUMAN_GROUPS: [&str; 5] = ["adult", "child", "toddler", "teen", "elder"];
const OLD_GROUPS: [&str; 7] = ["adult", "child", "toddler", "teen", "elder", "cat", "dog"];

fn has_tables(format: u32) -> bool {
    format >= 0x54
}

/// Whether a format stores the children and adults bits inverted.
pub fn inverts_ages(format: u32) -> bool {
    (0x44..0x52).contains(&format)
}

/// The names of the bits of `flags` (or of `flags2` if `second`) in a format.
pub fn flag_names(format: u32, second: bool) -> [&'static str; 16] {
    match (second, inverts_ages(format)) {
        (true, _) => FLAGS2,
        (false, true) => OLD_FLAGS,
        (false, false) => FLAGS,
    }
}

/// A motive's name by index.
pub fn motive_name(i: usize) -> String {
    MOTIVES
        .get(i)
        .map_or_else(|| format!("motive_{i}"), |m| (*m).to_owned())
}

fn motive_index(name: &str) -> Option<usize> {
    MOTIVES
        .iter()
        .position(|m| *m == name)
        .or_else(|| name.strip_prefix("motive_")?.parse().ok())
}

/// Motive group names of a format: human groups for 0x54 and later, fixed groups before.
pub fn group_name(format: u32, i: usize) -> String {
    let names: &[&str] = match (has_tables(format), fixed_group_count(format)) {
        (true, _) => &HUMAN_GROUPS,
        (false, 1) => &["all"],
        (false, _) => &OLD_GROUPS,
    };
    names.get(i).map_or_else(|| format!("group_{i}"), |n| (*n).to_owned())
}

fn group_index(format: u32, name: &str) -> Option<usize> {
    (0..fixed_group_count(format).max(HUMAN_GROUPS.len()))
        .find(|&i| group_name(format, i) == name)
        .or_else(|| name.strip_prefix("group_")?.parse().ok())
}

fn float(f: f32) -> String {
    if f.is_nan() {
        "nan".to_owned()
    } else if f.is_infinite() {
        if f > 0.0 { "inf" } else { "-inf" }.to_owned()
    } else {
        format!("{f:?}")
    }
}

/// Names for the comments unpack writes: the menu text of a string index and the name of the
/// tree an action or guard calls.
pub struct Notes<'a> {
    pub menu: &'a dyn Fn(u32) -> Option<String>,
    pub tree: &'a dyn Fn(u16) -> Option<String>,
}

/// The TOML form of a TTAB's bytes, or `None` if it doesn't parse into a table or wouldn't read
/// back to the same bytes.
pub fn to_toml(data: &[u8], notes: &Notes) -> Option<String> {
    let ttab = Ttab::parse(data).ok()?;
    let TtabBody::Table(t) = &ttab.body else { return None };
    let mut o = String::new();
    for field in filename_fields(&ttab.filename) {
        writeln!(o, "{field}").unwrap();
    }
    if t.legacy {
        o.push_str("legacy = true\n");
    }
    writeln!(o, "format = 0x{:X}", t.format).unwrap();
    if t.unknown != 0 {
        writeln!(o, "unknown = {}", t.unknown).unwrap();
    }
    match &t.name {
        Some(TableName::Long(n)) => writeln!(o, "{}", text_field("table_name", n)).unwrap(),
        Some(TableName::Short(n)) => {
            writeln!(o, "{}", text_field("table_name", n)).unwrap();
            o.push_str("table_name_length = \"u8\"\n");
        }
        None => {}
    }
    if !t.trailing.is_empty() {
        writeln!(o, "trailing = \"{}\"", hex(&t.trailing)).unwrap();
    }
    for (i, item) in t.interactions.iter().enumerate() {
        interaction(&mut o, t.format, i, item, notes);
    }
    (from_toml(&o).ok()? == data).then_some(o)
}

fn interaction(o: &mut String, format: u32, index: usize, it: &Interaction, notes: &Notes) {
    let comment = |text: Option<String>| {
        text.map(|t| format!("  # {}", t.replace('\n', " ")))
            .unwrap_or_default()
    };
    writeln!(
        o,
        "\n[[interaction]]  # {index}{}",
        comment((notes.menu)(it.string_index)).replacen("  #", ":", 1)
    )
    .unwrap();
    writeln!(o, "action = 0x{:04X}{}", it.action, comment((notes.tree)(it.action))).unwrap();
    if it.guard != 0 {
        writeln!(o, "guard = 0x{:04X}{}", it.guard, comment((notes.tree)(it.guard))).unwrap();
    }
    writeln!(o, "string = {}", it.string_index).unwrap();
    for (key, bits, second) in [("flags", it.flags, false), ("flags2", it.flags2, true)] {
        if bits != 0 {
            let names = flag_names(format, second);
            let set: Vec<_> = (0..16)
                .filter(|b| bits & 1 << b != 0)
                .map(|b| format!("\"{}\"", names[b]))
                .collect();
            writeln!(o, "{key} = [{}]", set.join(", ")).unwrap();
        }
    }
    match ATTENUATIONS.get(it.attenuation_code as usize) {
        Some(name) => writeln!(o, "attenuation = \"{name}\"").unwrap(),
        None => writeln!(o, "attenuation = {}", it.attenuation_code).unwrap(),
    }
    if it.attenuation_value.to_bits() != 0 {
        writeln!(o, "attenuation_value = {}", float(it.attenuation_value)).unwrap();
    }
    if it.autonomy != 0 {
        writeln!(o, "autonomy = {}", it.autonomy).unwrap();
    }
    if it.join_index != u32::MAX {
        writeln!(o, "join = {}", it.join_index).unwrap();
    }
    for (key, value) in [
        ("ui_display_type", it.ui_display_type as u32),
        ("facial_anim_type", it.facial_anim_type),
        ("icon_guid", it.icon_guid),
        ("icon_table_index", it.icon_table_index),
    ] {
        if value != 0 {
            writeln!(o, "{key} = {value}").unwrap();
        }
    }
    if it.mem_iterative_mult.to_bits() != 0 {
        writeln!(o, "mem_iterative_mult = {}", float(it.mem_iterative_mult)).unwrap();
    }
    match &it.motives {
        Motives::Groups(groups) => {
            for (g, group) in groups.iter().enumerate() {
                writeln!(o, "motives.{} = {}", group_name(format, g), entry_group(group)).unwrap();
            }
        }
        Motives::Tables { human, animal } => {
            for (g, group) in human.iter().enumerate() {
                writeln!(o, "human.{} = {}", group_name(format, g), entry_group(group)).unwrap();
            }
            for (g, slots) in animal.iter().enumerate() {
                writeln!(o, "animal.animal_{g} = {}", slot_group(slots)).unwrap();
            }
        }
    }
}

fn entry(e: &MotiveEntry) -> String {
    let fields: Vec<_> = [("min", e.min), ("delta", e.delta), ("type", e.kind)]
        .into_iter()
        .filter(|(_, v)| *v != 0)
        .map(|(k, v)| format!("{k} = {v}"))
        .collect();
    if fields.is_empty() {
        "{}".to_owned()
    } else {
        format!("{{ {} }}", fields.join(", "))
    }
}

fn is_zero(e: &MotiveEntry) -> bool {
    (e.min, e.delta, e.kind) == (0, 0, 0)
}

/// `{ count = N, fun = { … }, … }`: the entries that aren't all zero by motive, and the count
/// when it is more than the last of them needs.
fn entry_group(group: &[MotiveEntry]) -> String {
    let used = group.iter().rposition(|e| !is_zero(e)).map_or(0, |i| i + 1);
    let mut fields = Vec::new();
    if group.len() != used {
        fields.push(format!("count = {}", group.len()));
    }
    for (m, e) in group.iter().enumerate().filter(|(_, e)| !is_zero(e)) {
        fields.push(format!("{} = {}", motive_name(m), entry(e)));
    }
    if fields.is_empty() {
        "{}".to_owned()
    } else {
        format!("{{ {} }}", fields.join(", "))
    }
}

/// Like [`entry_group`], with a list of entries per motive.
fn slot_group(slots: &[Vec<MotiveEntry>]) -> String {
    let used = slots.iter().rposition(|s| !s.is_empty()).map_or(0, |i| i + 1);
    let mut fields = Vec::new();
    if slots.len() != used {
        fields.push(format!("count = {}", slots.len()));
    }
    for (m, slot) in slots.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
        let entries: Vec<_> = slot.iter().map(entry).collect();
        fields.push(format!("{} = [{}]", motive_name(m), entries.join(", ")));
    }
    if fields.is_empty() {
        "{}".to_owned()
    } else {
        format!("{{ {} }}", fields.join(", "))
    }
}

/// Reads the TOML form back into the TTAB's bytes.
pub fn from_toml(text: &str) -> Result<Vec<u8>> {
    let table: Table = toml::from_str(&super::normalize_newlines(text)).map_err(|e| FormError::new(e.to_string()))?;
    from_table(table)
}

/// Like [`from_toml`], from parsed TOML.
pub fn from_table(mut t: Table) -> Result<Vec<u8>> {
    let filename = take_filename(&mut t)?;
    let legacy = match t.remove("legacy") {
        Some(Value::Boolean(b)) => b,
        Some(_) => return Err(FormError::new("legacy must be true or false")),
        None => false,
    };
    let format = match t.remove("format") {
        Some(v) => integer(&v, "format", 0, u32::MAX as i64)? as u32,
        None => return Err(FormError::new("needs `format`")),
    };
    let unknown = match t.remove("unknown") {
        Some(v) => integer(&v, "unknown", 0, u32::MAX as i64)? as u32,
        None => 0,
    };
    let short = match t.remove("table_name_length") {
        Some(v) => match string(&v, "table_name_length")? {
            "u8" => true,
            "u32" => false,
            other => {
                return Err(FormError::new(format!(
                    "table_name_length {other:?} is not \"u8\" or \"u32\""
                )));
            }
        },
        None => false,
    };
    let name = take_text(&mut t, "table_name")?.map(|n| if short { TableName::Short(n) } else { TableName::Long(n) });
    if let Some(TableName::Short(n)) = &name
        && n.len() > 255
    {
        return Err(FormError::new("a u8-length table name is at most 255 bytes"));
    }
    let trailing = match t.remove("trailing") {
        Some(h) => hex_value(&h, "trailing")?,
        None => Vec::new(),
    };
    let items = t.remove("interaction").unwrap_or(Value::Array(Vec::new()));
    no_more_keys(&t, "")?;
    let interactions = array(&items, "interaction")?
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let at = format!("interaction[{i}]: ");
            let table = v
                .as_table()
                .ok_or_else(|| FormError::at(&at, format!("{at}must be a table")))?;
            parse_interaction(table.clone(), format, &at)
        })
        .collect::<Result<Vec<_>>>()?;
    if interactions.len() > 0xFFFF {
        return Err(FormError::new("a TTAB holds at most 65535 interactions"));
    }
    if legacy && (interactions.len() > 0x7FFF || !(8..0x8000).contains(&format)) {
        return Err(FormError::new(
            "a legacy TTAB has a format from 8 to 0x7FFF and at most 32767 interactions",
        ));
    }
    Ok(Ttab {
        filename,
        body: TtabBody::Table(plumb_resources::ttab::Table {
            legacy,
            format,
            unknown,
            interactions,
            name,
            trailing,
        }),
    }
    .to_bytes())
}

fn parse_interaction(mut t: Table, format: u32, at: &str) -> Result<Interaction> {
    let err = |m: String| FormError::at(at, format!("{at}{m}"));
    let mut num = |key: &str, max: i64, default: i64| -> Result<i64> {
        match t.remove(key) {
            Some(v) => integer(&v, &format!("{at}{key}"), 0, max),
            None => Ok(default),
        }
    };
    let mut it = Interaction {
        action: num("action", 0xFFFF, -1).and_then(|a| {
            if a < 0 {
                Err(err("needs `action`".into()))
            } else {
                Ok(a as u16)
            }
        })?,
        guard: num("guard", 0xFFFF, 0)? as u16,
        string_index: num("string", u32::MAX as i64, 0)? as u32,
        autonomy: num("autonomy", u32::MAX as i64, 0)? as u32,
        join_index: num("join", u32::MAX as i64, u32::MAX as i64)? as u32,
        ui_display_type: num("ui_display_type", 0xFFFF, 0)? as u16,
        facial_anim_type: num("facial_anim_type", u32::MAX as i64, 0)? as u32,
        icon_guid: num("icon_guid", u32::MAX as i64, 0)? as u32,
        icon_table_index: num("icon_table_index", u32::MAX as i64, 0)? as u32,
        ..Interaction::default()
    };
    for (key, second) in [("flags", false), ("flags2", true)] {
        let bits = match t.remove(key) {
            None => 0,
            Some(Value::Integer(i)) => u16::try_from(i).map_err(|_| err(format!("{key} must fit 16 bits")))?,
            Some(Value::Array(names)) => {
                let table = flag_names(format, second);
                let mut bits = 0u16;
                for n in &names {
                    let n = string(n, key)?;
                    let b = table
                        .iter()
                        .position(|f| *f == n)
                        .ok_or_else(|| err(format!("unknown {key} name {n:?} for format 0x{format:X}")))?;
                    bits |= 1 << b;
                }
                bits
            }
            Some(_) => return Err(err(format!("{key} must be a list of names"))),
        };
        if second {
            it.flags2 = bits;
        } else {
            it.flags = bits;
        }
    }
    it.attenuation_code = match t.remove("attenuation") {
        None => 0,
        Some(Value::String(s)) => ATTENUATIONS
            .iter()
            .position(|a| *a == s)
            .ok_or_else(|| err(format!("unknown attenuation {s:?}")))? as u32,
        Some(v) => integer(&v, "attenuation", 0, u32::MAX as i64)? as u32,
    };
    let mut float = |key: &str| -> Result<f32> {
        match t.remove(key) {
            None => Ok(0.0),
            Some(v) => v
                .as_float()
                .or_else(|| v.as_integer().map(|i| i as f64))
                .map(|f| f as f32)
                .ok_or_else(|| err(format!("{key} must be a number"))),
        }
    };
    it.attenuation_value = float("attenuation_value")?;
    it.mem_iterative_mult = float("mem_iterative_mult")?;
    for (key, value, since) in [
        ("ui_display_type", it.ui_display_type as u32, 0x45),
        ("facial_anim_type", it.facial_anim_type, 0x46),
        ("mem_iterative_mult", it.mem_iterative_mult.to_bits(), 0x4A),
        ("icon_guid", it.icon_guid, 0x4C),
        ("icon_table_index", it.icon_table_index, 0x4C),
    ] {
        if value != 0 && format < since {
            return Err(err(format!("{key} needs format 0x{since:X} or later")));
        }
    }

    let motives = t.remove("motives");
    let human = t.remove("human");
    let animal = t.remove("animal");
    it.motives = if has_tables(format) {
        if motives.is_some() {
            return Err(err(
                "format 0x54 and later have `human` and `animal`, not `motives`".into()
            ));
        }
        Motives::Tables {
            human: groups(human, format, at, "human", |v, at| entry_list(v, at))?,
            animal: animal_groups(animal, at)?,
        }
    } else {
        if human.is_some() || animal.is_some() {
            return Err(err(
                "formats before 0x54 have `motives`, not `human` and `animal`".into()
            ));
        }
        let mut g = groups(motives, format, at, "motives", |v, at| entry_list(v, at))?;
        let n = fixed_group_count(format);
        if g.len() > n {
            return Err(err(format!("format 0x{format:X} has {n} motive groups")));
        }
        g.resize(n, Vec::new());
        Motives::Groups(g)
    };
    no_more_keys(&t, at)?;
    Ok(it)
}

/// Named groups in index order; groups missing before the last one are empty.
fn groups<T: Default + Clone>(
    v: Option<Value>,
    format: u32,
    at: &str,
    key: &str,
    group: impl Fn(&Value, &str) -> Result<T>,
) -> Result<Vec<T>> {
    let Some(v) = v else { return Ok(Vec::new()) };
    let t = v
        .as_table()
        .ok_or_else(|| FormError::at(&format!("{at}{key}"), format!("{at}{key} must be a table of groups")))?;
    let mut out = Vec::new();
    for (name, g) in t {
        let i = group_index(format, name).ok_or_else(|| {
            FormError::at(
                &format!("{at}{key}.{name}"),
                format!("{at}unknown {key} group `{name}`"),
            )
        })?;
        if out.len() <= i {
            out.resize(i + 1, T::default());
        }
        out[i] = group(g, &format!("{at}{key}.{name}: "))?;
    }
    Ok(out)
}

fn animal_groups(v: Option<Value>, at: &str) -> Result<Vec<Vec<Vec<MotiveEntry>>>> {
    let Some(v) = v else { return Ok(Vec::new()) };
    let t = v
        .as_table()
        .ok_or_else(|| FormError::at(&format!("{at}animal"), format!("{at}animal must be a table of groups")))?;
    let mut out = Vec::new();
    for (name, g) in t {
        let i: usize = name
            .strip_prefix("animal_")
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| {
                FormError::at(
                    &format!("{at}animal.{name}"),
                    format!("{at}unknown animal group `{name}`"),
                )
            })?;
        if out.len() <= i {
            out.resize(i + 1, Vec::new());
        }
        out[i] = slot_list(g, &format!("{at}animal.{name}: "))?;
    }
    Ok(out)
}

/// The motive keys and `count` of a group table.
fn motive_table<T: Default + Clone>(
    v: &Value,
    at: &str,
    item: impl Fn(&Value, &str) -> Result<T>,
    used: impl Fn(&T) -> bool,
) -> Result<Vec<T>> {
    let t = v
        .as_table()
        .ok_or_else(|| FormError::at(at, format!("{at}must be a table")))?;
    let mut out: Vec<T> = Vec::new();
    let mut count = None;
    for (key, value) in t {
        if key == "count" {
            count = Some(integer(value, &format!("{at}count"), 0, i32::MAX as i64)? as usize);
            continue;
        }
        let m = motive_index(key)
            .ok_or_else(|| FormError::at(&format!("{at}{key}"), format!("{at}unknown motive `{key}`")))?;
        if out.len() <= m {
            out.resize(m + 1, T::default());
        }
        out[m] = item(value, &format!("{at}{key}: "))?;
    }
    if let Some(n) = count {
        if out.iter().skip(n).any(&used) {
            return Err(FormError::at(at, format!("{at}an entry lies past count = {n}")));
        }
        out.resize(n, T::default());
    }
    Ok(out)
}

fn entry_list(v: &Value, at: &str) -> Result<Vec<MotiveEntry>> {
    motive_table(v, at, parse_entry, |e| !is_zero(e))
}

fn slot_list(v: &Value, at: &str) -> Result<Vec<Vec<MotiveEntry>>> {
    motive_table(
        v,
        at,
        |v, at| {
            array(v, at)?
                .iter()
                .enumerate()
                .map(|(i, e)| parse_entry(e, &format!("{at}[{i}] ")))
                .collect()
        },
        |s: &Vec<MotiveEntry>| !s.is_empty(),
    )
}

fn parse_entry(v: &Value, at: &str) -> Result<MotiveEntry> {
    let t = v
        .as_table()
        .ok_or_else(|| FormError::at(at, format!("{at}must be {{ min, delta, type }}")))?;
    let mut t = t.clone();
    let mut field = |key: &str| -> Result<i16> {
        match t.remove(key) {
            Some(v) => Ok(integer(&v, &format!("{at}{key}"), i16::MIN as i64, i16::MAX as i64)? as i16),
            None => Ok(0),
        }
    };
    let e = MotiveEntry {
        min: field("min")?,
        delta: field("delta")?,
        kind: field("type")?,
    };
    no_more_keys(&t, at)?;
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes() -> Notes<'static> {
        Notes {
            menu: &|i| (i == 0).then(|| "Juggle".to_owned()),
            tree: &|i| (i == 0x1001).then(|| "Juggle - Main".to_owned()),
        }
    }

    fn ttab(format: u32, interactions: Vec<Interaction>, name: Option<TableName>) -> Vec<u8> {
        Ttab {
            filename: [0; 64],
            body: TtabBody::Table(plumb_resources::ttab::Table {
                legacy: false,
                format,
                unknown: 0,
                interactions,
                name,
                trailing: Vec::new(),
            }),
        }
        .to_bytes()
    }

    fn e(min: i16, delta: i16, kind: i16) -> MotiveEntry {
        MotiveEntry { min, delta, kind }
    }

    #[test]
    fn new_format() {
        let mut human = vec![vec![MotiveEntry::default(); 16], Vec::new()];
        human[0][15] = e(45, 25, 35);
        let it = Interaction {
            action: 0x1001,
            guard: 0x1002,
            flags: 0x0841,
            attenuation_code: 3,
            autonomy: 50,
            join_index: u32::MAX,
            motives: Motives::Tables {
                human,
                animal: vec![vec![vec![], vec![e(0, 0, 0), e(20, 50, 35)]]],
            },
            ..Interaction::default()
        };
        let data = ttab(0x54, vec![it], Some(TableName::Long(b"Interactions".to_vec())));
        let text = to_toml(&data, &notes()).unwrap();
        assert_eq!(
            text,
            "format = 0x54\ntable_name = \"Interactions\"\n\n\
             [[interaction]]  # 0: Juggle\n\
             action = 0x1001  # Juggle - Main\n\
             guard = 0x1002\n\
             string = 0\n\
             flags = [\"visitor\", \"adults\", \"teens\"]\n\
             attenuation = \"moderate\"\n\
             autonomy = 50\n\
             human.adult = { fun = { min = 45, delta = 25, type = 35 } }\n\
             human.child = {}\n\
             animal.animal_0 = { scratch_chew = [{}, { min = 20, delta = 50, type = 35 }] }\n"
        );
    }

    #[test]
    fn old_formats() {
        let mut groups = vec![vec![MotiveEntry::default(); 16]; 7];
        groups[0][7] = e(-10, 30, 4);
        let it = Interaction {
            action: 0x100,
            flags: 0x0070,
            attenuation_value: 0.5,
            join_index: 2,
            ui_display_type: 1,
            facial_anim_type: 3,
            motives: Motives::Groups(groups),
            ..Interaction::default()
        };
        let data = ttab(0x48, vec![it], Some(TableName::Short(b"untitled tree table".to_vec())));
        let text = to_toml(&data, &notes()).unwrap();
        assert!(
            text.contains("flags = [\"not_children\", \"two_way\", \"not_adults\"]"),
            "{text}"
        );
        assert!(
            text.contains("motives.adult = { count = 16, hunger = { min = -10, delta = 30, type = 4 } }"),
            "{text}"
        );
        assert!(text.contains("motives.dog = { count = 16 }"), "{text}");
        assert!(text.contains("table_name_length = \"u8\""), "{text}");
        assert!(
            text.contains("attenuation = \"custom\"\nattenuation_value = 0.5"),
            "{text}"
        );
    }

    #[test]
    fn rejects_fields_the_format_lacks() {
        let base = "format = 0x44\n[[interaction]]\naction = 1\n";
        assert!(from_toml(base).is_ok());
        assert!(from_toml(&format!("{base}facial_anim_type = 3\n")).is_err());
        assert!(from_toml(&format!("{base}human.adult = {{}}\n")).is_err());
        assert!(from_toml(&format!("{base}flags = [\"adults\"]\n")).is_err());
    }
}
