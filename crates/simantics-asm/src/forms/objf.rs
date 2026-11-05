//! OBJf function tables as TOML. The format is specified in
//! `docs/formats/source-tree.md#function-tables`; the fields follow
//! `docs/formats/small-resources.md#objf`.
//!
//! ```toml
//! name = "Object Function Table"
//! events = 57
//! init = 0x1000                              # Function - Init
//! main = { action = 0x1001, guard = 0x1002 }  # Function - Main
//! ```

use std::fmt::Write as _;

use plumb_resources::Objf;
use plumb_resources::objf::{Hook, MAGIC};
use toml::{Table, Value};

use super::{FormError, Result, filename_fields, hex, hex_value, integer, take_filename};

/// Event names by number, from Maxis' STR# 0xF5.
const EVENTS: [&str; 59] = [
    "init",
    "main",
    "load",
    "cleanup",
    "queue_skipped",
    "allow_intersection",
    "wall_adjacency_changed",
    "room_changed",
    "dynamic_multi_tile_update",
    "placement",
    "pickup",
    "user_placement",
    "user_pickup",
    "level_info_request",
    "serving_surface",
    "portal",
    "gardening",
    "wash_hands",
    "prep",
    "cook",
    "surface",
    "dispose",
    "food",
    "pickup_from_slot",
    "wash_dish",
    "eating_surface",
    "sit",
    "stand",
    "clean",
    "repair",
    "ui_event",
    "restock",
    "wash_clothes",
    "start_live_mode",
    "stop_live_mode",
    "link_objects",
    "message_handler",
    "pre_route",
    "post_route",
    "goal_check",
    "reaction_handler",
    "along_route_callback",
    "awareness",
    "reset",
    "look_at_target",
    "walk_over",
    "utility_state_change",
    "set_model_by_type",
    "get_model_type",
    "delete",
    "user_delete",
    "just_moved_in",
    "prevent_place_in_slot",
    "global_awareness",
    "object_updated_by_design_mode",
    "add_object_info_to_inventory_token",
    "extract_object_info_from_inventory_token",
    "swimming_change",
    "on_click",
];

/// The name of OBJf event `i`, as the TOML form writes it.
pub fn event_name(i: usize) -> String {
    EVENTS.get(i).map_or_else(|| format!("event_{i}"), |n| (*n).to_owned())
}

pub fn event_number(key: &str) -> Option<usize> {
    EVENTS
        .iter()
        .position(|n| *n == key)
        .or_else(|| key.strip_prefix("event_")?.parse().ok().filter(|&i| i >= EVENTS.len()))
}

/// The TOML form of an OBJf's bytes, or `None` if it doesn't parse or the form wouldn't read back
/// to the same bytes. `tree` names a BHAV instance for the comments.
pub fn to_toml(data: &[u8], tree: &dyn Fn(u16) -> Option<String>) -> Option<String> {
    let objf = Objf::parse(data).ok()?;
    let mut o = String::new();
    for field in filename_fields(&objf.filename) {
        writeln!(o, "{field}").unwrap();
    }
    if objf.unknown != [0, 0] {
        writeln!(o, "unknown = [{}, {}]", objf.unknown[0], objf.unknown[1]).unwrap();
    }
    if objf.magic != MAGIC {
        writeln!(o, "magic = 0x{:08X}", objf.magic).unwrap();
    }
    if !objf.trailing.is_empty() {
        writeln!(o, "trailing = \"{}\"", hex(&objf.trailing)).unwrap();
    }
    let used = objf
        .hooks
        .iter()
        .rposition(|h| *h != Hook::default())
        .map_or(0, |i| i + 1);
    if objf.hooks.len() != used {
        writeln!(o, "events = {}", objf.hooks.len()).unwrap();
    }
    for (i, h) in objf.hooks.iter().enumerate().filter(|(_, h)| **h != Hook::default()) {
        let value = match h.guard {
            0 => format!("0x{:04X}", h.action),
            guard => format!("{{ action = 0x{:04X}, guard = 0x{guard:04X} }}", h.action),
        };
        let guard = (h.guard != 0)
            .then(|| tree(h.guard))
            .flatten()
            .map(|g| format!("guard: {g}"));
        let notes: Vec<String> = [tree(h.action), guard].into_iter().flatten().collect();
        let comment = match notes.is_empty() {
            true => String::new(),
            false => format!("  # {}", notes.join("; ").replace('\n', " ")),
        };
        writeln!(o, "{} = {value}{comment}", event_name(i)).unwrap();
    }
    (from_toml(&o).ok()? == data).then_some(o)
}

/// Reads the TOML form back into the OBJf's bytes.
pub fn from_toml(text: &str) -> Result<Vec<u8>> {
    let table: Table = toml::from_str(&super::normalize_newlines(text)).map_err(|e| FormError::new(e.to_string()))?;
    from_table(table)
}

/// Like [`from_toml`], from parsed TOML.
pub fn from_table(mut t: Table) -> Result<Vec<u8>> {
    let filename = take_filename(&mut t)?;
    let word = |v: &Value, what: &str| integer(v, what, 0, u32::MAX as i64).map(|i| i as u32);
    let unknown = match t.remove("unknown") {
        Some(Value::Array(a)) if a.len() == 2 => [word(&a[0], "unknown")?, word(&a[1], "unknown")?],
        Some(_) => return Err(FormError::at("unknown", "unknown must be two numbers")),
        None => [0, 0],
    };
    let magic = t
        .remove("magic")
        .map(|m| word(&m, "magic"))
        .transpose()?
        .unwrap_or(MAGIC);
    let trailing = match t.remove("trailing") {
        Some(h) => hex_value(&h, "trailing")?,
        None => Vec::new(),
    };
    let events = t
        .remove("events")
        .map(|e| integer(&e, "events", 0, 0xFFFF))
        .transpose()?;

    let mut hooks = Vec::new();
    for (key, value) in t {
        let i = event_number(&key).ok_or_else(|| FormError::at(&key, format!("unknown event `{key}`")))?;
        let instance = |v: &Value, what: &str| integer(v, &format!("{key}.{what}"), 0, 0xFFFF).map(|i| i as u16);
        let hook = match &value {
            Value::Table(h) => {
                if let Some(k) = h.keys().find(|k| *k != "action" && *k != "guard") {
                    return Err(FormError::at(
                        &format!("{key}.{k}"),
                        format!("{key}: unknown key `{k}`"),
                    ));
                }
                Hook {
                    action: h.get("action").map(|v| instance(v, "action")).transpose()?.unwrap_or(0),
                    guard: h.get("guard").map(|v| instance(v, "guard")).transpose()?.unwrap_or(0),
                }
            }
            v => Hook {
                action: instance(v, "action")?,
                guard: 0,
            },
        };
        if hooks.len() <= i {
            hooks.resize(i + 1, Hook::default());
        }
        hooks[i] = hook;
    }
    if let Some(events) = events {
        let events = events as usize;
        if events < hooks.len() {
            return Err(FormError::new(format!(
                "events is {events}, but `{}` is set",
                event_name(hooks.len() - 1)
            )));
        }
        hooks.resize(events, Hook::default());
    }
    Ok(Objf {
        filename,
        unknown,
        magic,
        hooks,
        trailing,
    }
    .to_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hooks: &[(u16, u16)], magic: u32, trailing: &[u8]) -> Vec<u8> {
        let mut filename = [0; plumb_resources::bin::FILENAME_LEN];
        filename[..5].copy_from_slice(b"OBJf!");
        Objf {
            filename,
            unknown: [0, 0],
            magic,
            hooks: hooks.iter().map(|&(guard, action)| Hook { guard, action }).collect(),
            trailing: trailing.to_vec(),
        }
        .to_bytes()
    }

    #[test]
    fn named_events() {
        let data = bytes(&[(0, 0x1000), (0x1002, 0x1001), (0, 0), (0, 0)], MAGIC, &[]);
        let names = |i: u16| (i == 0x1000).then(|| "Function - Init".to_owned());
        let text = to_toml(&data, &names).unwrap();
        assert_eq!(
            text,
            "name = \"OBJf!\"\nevents = 4\ninit = 0x1000  # Function - Init\nmain = { action = 0x1001, guard = 0x1002 }\n"
        );
    }

    #[test]
    fn events_past_the_named_ones_and_the_zero_variant() {
        let mut hooks = vec![(0, 0); 61];
        hooks[60] = (0, 0x2001);
        let data = bytes(&hooks, MAGIC, &[]);
        let text = to_toml(&data, &|_| None).unwrap();
        assert!(text.contains("event_60 = 0x2001"), "{text}");

        let zeros = bytes(&[], 0, &[0; 64]);
        let text = to_toml(&zeros, &|_| None).unwrap();
        assert!(text.contains("magic = 0x00000000"), "{text}");
    }

    #[test]
    fn rejects_bad_input() {
        assert!(from_toml("inti = 0x1000").is_err());
        assert!(from_toml("events = 1\nmain = 0x1000").is_err());
        assert!(from_toml("main = { action = 1, gaurd = 2 }").is_err());
        assert!(from_toml("event_3 = 0x1000").is_err());
    }
}
