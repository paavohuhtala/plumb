//! OBJD object definitions as TOML: the 108 data fields by name. The format is specified in
//! `docs/formats/source-tree.md#object-definitions`; the field list follows
//! `docs/formats/objd.md`.
//!
//! ```toml
//! name = "TwoJeffs - Sim Blender"
//! version = 0x8C
//! type = "normal"
//! guid = 0x4C8AF5E1
//! interaction_table_id = 0x81
//! price = 25
//! ```

use std::fmt::Write as _;

use plumb_resources::Objd;
use plumb_resources::objd::FIELD_COUNT;
use toml::{Table, Value};

use super::{
    FormError, Result, filename_fields, hex, hex_value, integer, no_more_keys, take_filename, take_text, text_field,
};

/// How a field is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Dec,
    Signed,
    Hex,
    /// Two fields, low word first, as one 32-bit hex value.
    Hex32,
    /// The object type, by name where one is known.
    Type,
}

use Kind::*;

/// Every field by index; the second field of a [`Hex32`] pair has no entry of its own.
const FIELDS: &[(usize, &str, Kind)] = &[
    (0x00, "version", Hex),
    (0x01, "version_2", Dec),
    (0x02, "initial_stack_size", Dec),
    (0x03, "default_wall_adjacent_flags", Hex),
    (0x04, "default_placement_flags", Hex),
    (0x05, "default_wall_placement_flags", Hex),
    (0x06, "default_allowed_height_flags", Hex),
    (0x07, "interaction_table_id", Hex),
    (0x08, "interaction_group", Dec),
    (0x09, "type", Type),
    (0x0A, "multi_tile_master_id", Dec),
    (0x0B, "multi_tile_sub_index", Signed),
    (0x0C, "use_default_placement_flags", Dec),
    (0x0D, "look_at_score", Dec),
    (0x0E, "guid", Hex32),
    (0x10, "item_is_unlockable", Dec),
    (0x11, "catalog_use_flags", Hex),
    (0x12, "price", Dec),
    (0x13, "body_strings_id", Hex),
    (0x14, "slots_id", Hex),
    (0x15, "diagonal_selector_guid", Hex32),
    (0x17, "grid_aligned_selector_guid", Hex32),
    (0x19, "object_ownership_flags", Hex),
    (0x1A, "ignore_global_sim_field_in_cas_lot", Dec),
    (0x1B, "cannot_move_out_with", Dec),
    (0x1C, "hauntable", Dec),
    (0x1D, "proxy_guid", Hex32),
    (0x1F, "slot_group", Dec),
    (0x20, "aspiration_flags", Hex),
    (0x21, "memory_nice_bad", Signed),
    (0x22, "sale_price", Dec),
    (0x23, "initial_depreciation", Dec),
    (0x24, "daily_depreciation", Dec),
    (0x25, "self_depreciating", Dec),
    (0x26, "depreciation_limit", Dec),
    (0x27, "room_sort_flags", Hex),
    (0x28, "function_sort_flags", Hex),
    (0x29, "catalog_strings_id", Hex),
    (0x2A, "is_global_sim_object", Dec),
    (0x2B, "tooltip_name_type", Dec),
    (0x2C, "template_version", Dec),
    (0x2D, "niceness_multiplier", Dec),
    (0x2E, "no_duplicate_on_placement", Dec),
    (0x2F, "want_category", Dec),
    (0x30, "no_new_name_from_template", Dec),
    (0x31, "object_version", Dec),
    (0x32, "default_thumbnail_id", Hex),
    (0x33, "motive_effects_id", Hex),
    (0x34, "job_object_guid", Hex32),
    (0x36, "catalog_popup_id", Hex),
    (0x37, "ignore_current_model_index_in_icons", Dec),
    (0x38, "level_offset", Signed),
    (0x39, "shadow_type", Dec),
    (0x3A, "num_attributes", Dec),
    (0x3B, "num_object_arrays", Dec),
    (0x3C, "for_sale_flags", Hex),
    (0x3D, "front_direction", Dec),
    (0x3E, "unused_3e", Hex),
    (0x3F, "multi_tile_lead_object", Dec),
    (0x40, "valid_ep_flags_1", Hex),
    (0x41, "valid_ep_flags_2", Hex),
    (0x42, "chair_entry_flags", Hex),
    (0x43, "tile_width", Dec),
    (0x44, "inhibit_suit_copying", Dec),
    (0x45, "build_mode_type", Hex),
    (0x46, "original_guid", Hex32),
    (0x48, "default_graphic", Hex32),
    (0x4A, "build_mode_subsort", Hex),
    (0x4B, "selector_category", Dec),
    (0x4C, "selector_sub_category", Dec),
    (0x4D, "footprint_mask", Hex),
    (0x4E, "extend_footprint", Dec),
    (0x4F, "object_size", Dec),
    (0x50, "unused_50", Hex),
    (0x51, "unused_51", Hex),
    (0x52, "rating_hunger", Signed),
    (0x53, "rating_comfort", Signed),
    (0x54, "rating_hygiene", Signed),
    (0x55, "rating_bladder", Signed),
    (0x56, "rating_energy", Signed),
    (0x57, "rating_fun", Signed),
    (0x58, "rating_room", Signed),
    (0x59, "rating_skill_flags", Hex),
    (0x5A, "num_type_attributes", Dec),
    (0x5B, "misc_flags", Hex),
    (0x5C, "unused_5c", Hex32),
    (0x5E, "function_sub_sort", Hex),
    (0x5F, "downtown_sort", Hex),
    (0x60, "keep_buying", Dec),
    (0x61, "vacation_sort", Hex),
    (0x62, "reset_lot_action", Dec),
    (0x63, "object_type_3d", Dec),
    (0x64, "community_sort", Hex),
    (0x65, "dream_flags", Hex),
    (0x66, "thumbnail_flags", Hex),
    (0x67, "rating_scratch", Signed),
    (0x68, "rating_chew", Signed),
    (0x69, "unused_69", Hex),
    (0x6A, "unused_6a", Hex),
    (0x6B, "requirements", Hex),
];

/// Object types by value (SimPE's `ObjectTypes`).
const TYPES: &[(u16, &str)] = &[
    (0, "unknown"),
    (2, "person"),
    (4, "normal"),
    (5, "architectural_support"),
    (7, "sim_type"),
    (8, "door"),
    (9, "window"),
    (10, "stairs"),
    (11, "modular_stairs"),
    (12, "modular_stairs_portal"),
    (13, "vehicle"),
    (14, "outfit"),
    (15, "memory"),
    (16, "template"),
    (19, "tiles"),
];

/// The name of object type `value` as the TOML form writes it.
pub fn object_type_name(value: u16) -> Option<&'static str> {
    TYPES.iter().find(|(v, _)| *v == value).map(|(_, t)| *t)
}

/// Fields written even when zero.
fn always_written(index: usize) -> bool {
    matches!(index, 0x00 | 0x09 | 0x0E)
}

/// The TOML form of an OBJD's bytes and, if it has one, its name reference (NREF, the plain
/// name stored under the OBJD's key), or `None` if the OBJD doesn't parse or the form wouldn't
/// read back to the same bytes.
pub fn to_toml(data: &[u8], nref: Option<&[u8]>) -> Option<String> {
    let objd = Objd::parse(data).ok()?;
    let f = &objd.fields;
    let mut o = String::new();
    for field in filename_fields(&objd.filename) {
        writeln!(o, "{field}").unwrap();
    }
    if let Some(nref) = nref {
        writeln!(o, "{}", text_field("name_reference", nref)).unwrap();
    }
    let filename_name = &objd.filename[..objd.filename.iter().position(|&b| b == 0).unwrap_or(64)];
    match &objd.name {
        Some(n) if n == filename_name => {}
        Some(n) => writeln!(o, "{}", text_field("stored_name", n)).unwrap(),
        None => o.push_str("has_stored_name = false\n"),
    }
    if !objd.trailing.is_empty() {
        writeln!(o, "trailing = \"{}\"", hex(&objd.trailing)).unwrap();
    }
    for &(i, name, kind) in FIELDS {
        let value = match kind {
            Hex32 => f[i] as u32 | (f[i + 1] as u32) << 16,
            _ => f[i] as u32,
        };
        if value == 0 && !always_written(i) {
            continue;
        }
        let text = match kind {
            Dec => format!("{value}"),
            Signed => format!("{}", value as u16 as i16),
            Hex => format!("0x{value:X}"),
            Hex32 => format!("0x{value:08X}"),
            Type => match TYPES.iter().find(|(v, _)| *v as u32 == value) {
                Some((_, t)) => format!("\"{t}\""),
                None => format!("{value}"),
            },
        };
        writeln!(o, "{name} = {text}").unwrap();
    }
    let (objd, name_reference) = from_toml(&o).ok()?;
    (objd == data && name_reference.as_deref() == nref).then_some(o)
}

/// Reads the TOML form back into the OBJD's bytes and its NREF's, if it names one.
pub fn from_toml(text: &str) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let table: Table = toml::from_str(&super::normalize_newlines(text)).map_err(|e| FormError::new(e.to_string()))?;
    from_table(table)
}

/// Like [`from_toml`], from parsed TOML.
pub fn from_table(mut t: Table) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let filename = take_filename(&mut t)?;
    let name_reference = take_text(&mut t, "name_reference")?;
    let stored_name = take_text(&mut t, "stored_name")?;
    let has_stored_name = match t.remove("has_stored_name") {
        Some(v) => v
            .as_bool()
            .ok_or_else(|| FormError::at("has_stored_name", "has_stored_name must be true or false"))?,
        None => true,
    };
    let trailing = match t.remove("trailing") {
        Some(h) => hex_value(&h, "trailing")?,
        None => Vec::new(),
    };
    let mut fields = [0u16; FIELD_COUNT];
    for &(i, name, kind) in FIELDS {
        let Some(v) = t.remove(name) else { continue };
        match kind {
            Hex32 => {
                let v = integer(&v, name, 0, u32::MAX as i64)? as u32;
                fields[i] = v as u16;
                fields[i + 1] = (v >> 16) as u16;
            }
            Type => {
                fields[i] = match &v {
                    Value::String(s) => TYPES
                        .iter()
                        .find(|(_, t)| t == s)
                        .map(|(v, _)| *v)
                        .ok_or_else(|| FormError::at(name, format!("unknown object type {s:?}")))?,
                    _ => integer(&v, name, 0, u16::MAX as i64)? as u16,
                };
            }
            // Any 16-bit spelling, signed or not.
            _ => fields[i] = integer(&v, name, i16::MIN as i64, u16::MAX as i64)? as u16,
        }
    }
    no_more_keys(&t, "")?;
    let name = match (has_stored_name, stored_name) {
        (false, None) => None,
        (false, Some(_)) => {
            return Err(FormError::at(
                "stored_name",
                "stored_name given with has_stored_name = false",
            ));
        }
        (true, Some(n)) => Some(n),
        (true, None) => Some(filename[..filename.iter().position(|&b| b == 0).unwrap_or(64)].to_vec()),
    };
    let objd = Objd {
        filename,
        fields,
        name,
        trailing,
    };
    Ok((objd.to_bytes(), name_reference))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plumb_resources::objd::field;

    #[test]
    fn named_fields() {
        let mut filename = [0; 64];
        filename[..5].copy_from_slice(b"Chair");
        let mut fields = [0; FIELD_COUNT];
        fields[field::VERSION] = 0x8C;
        fields[field::TYPE] = 4;
        fields[field::GUID] = 0x5678;
        fields[field::GUID + 1] = 0x1234;
        fields[0x12] = 350;
        fields[field::MULTI_TILE_SUB_INDEX] = 0xFFFF;
        let data = Objd {
            filename,
            fields,
            name: Some(b"Chair".to_vec()),
            trailing: vec![],
        }
        .to_bytes();
        let text = to_toml(&data, Some(b"Chair_Ref")).unwrap();
        assert_eq!(
            text,
            "name = \"Chair\"\nname_reference = \"Chair_Ref\"\nversion = 0x8C\ntype = \"normal\"\nmulti_tile_sub_index = -1\nguid = 0x12345678\nprice = 350\n"
        );
    }

    #[test]
    fn odd_names_and_tails_round_trip() {
        let mut objd = Objd {
            filename: [0; 64],
            fields: [0; FIELD_COUNT],
            name: Some(b"Other".to_vec()),
            trailing: vec![1, 2],
        };
        objd.fields[field::TYPE] = 99;
        let data = objd.to_bytes();
        let text = to_toml(&data, None).unwrap();
        assert!(
            text.contains("stored_name = \"Other\"") && text.contains("type = 99"),
            "{text}"
        );
        objd.name = None;
        let data = objd.to_bytes();
        assert_eq!(from_toml(&to_toml(&data, None).unwrap()).unwrap(), (data, None));
    }

    #[test]
    fn every_field_is_named_once() {
        let mut covered = [false; FIELD_COUNT];
        for &(i, _, kind) in FIELDS {
            for j in [i].into_iter().chain((kind == Hex32).then_some(i + 1)) {
                assert!(!covered[j], "field {j:#X} twice");
                covered[j] = true;
            }
        }
        assert!(covered.iter().all(|&c| c));
    }
}
