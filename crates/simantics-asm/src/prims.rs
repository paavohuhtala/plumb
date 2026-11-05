//! Operand descriptions of individual primitives. Layouts follow
//! `docs/research/primitives.md` (from PJSE's decoders); field names are this toolchain's.

use crate::names::*;
use crate::owner::{DataRef, LITERAL, LOCAL, PARAM, STACK_ID, TEMP};
use crate::prim::Kind::{Args, Choice, Enum, Fixed, Hex, Index1, Mode, Num, Owner, Scaled, Signed};
use crate::prim::Loc::{Bits, Byte, Dword, Split, Word};
use crate::prim::{Field, Kind, Loc, Names, PrimSpec, When, field, flag};

pub fn spec(opcode: u8) -> Option<&'static PrimSpec> {
    SPECS.iter().find(|s| s.opcode == opcode)
}

pub static SPECS: &[PrimSpec] = &[
    SLEEP,
    GENERIC_SIMS_CALL,
    FIND_BEST_INTERACTION,
    REFRESH,
    RANDOM,
    DISTANCE,
    DIRECTION,
    PUSH_INTERACTION,
    FIND_BEST_OBJECT,
    BREAK_POINT,
    FIND_LOCATION,
    IDLE_FOR_INPUT,
    REMOVE_OBJECT,
    MAKE_NEW_CHARACTER,
    RUN_FUNCTIONAL_TREE,
    TURN_BODY,
    SOUND_EVENT,
    RELATIONSHIP,
    GO_TO_RELATIVE,
    RUN_TREE_BY_NAME,
    ALTER_BUDGET,
    SET_MOTIVE_CHANGE,
    GOSUB_ACTION,
    SET_TO_NEXT,
    TEST_OBJECT_TYPE,
    FIND_WORST_MOTIVES,
    UI_EFFECT,
    CAMERA_CONTROL,
    DIALOG,
    TEST_INTERACTING_WITH,
    CREATE_OBJECT,
    GO_TO_ROUTING_SLOT,
    SNAP,
    STOP_ALL_SOUNDS,
    NOTIFY_OUT_OF_IDLE,
    ACTION_STRING,
    MANAGE_INVENTORY,
    ANIMATE_OBJECT,
    ANIMATE_SIM,
    ANIMATE_OVERLAY,
    ANIMATE_STOP,
    CHANGE_MATERIAL,
    LOOK_AT,
    CHANGE_LIGHT,
    EFFECT,
    SNAP_INTO,
    LOCOMOTION_ANIMS,
    DEBUG,
    REACH_PUT,
    AGE,
    ARRAY_OP,
    MESSAGE,
    RAY_TRACE,
    CHANGE_OUTFIT,
    ON_TIMER,
    CINEMATIC,
    WANT_SATISFY,
    FOLLOW_SIM,
    LUA,
];

const SCOPES: Names = &[(0, "private"), (1, "semiglobal"), (2, "global")];

/// Animate Sim priorities; the game also accepts 3.
const PRIORITIES: Names = &[(0, "low"), (1, "medium"), (2, "high"), (3, "highest")];

/// Animation string tables (STR# instances); 0x80 is the global adult table.
const ANIM_TABLES: Names = &[
    (0x80, "global_adult"),
    (0x81, "adult"),
    (0x82, "child"),
    (0x83, "social"),
    (0x84, "locomotion"),
    (0x86, "object"),
    (0x89, "toddler"),
    (0x8A, "teen"),
    (0x8B, "elder"),
    (0x8C, "cat"),
    (0x8D, "dog"),
    (0x91, "baby"),
    (0x92, "reach"),
    (0x99, "puppy"),
    (0x9A, "kitten"),
    (0x9B, "small_dog"),
    (0x9C, "elder_large_dog"),
    (0x9D, "elder_small_dog"),
    (0x9E, "elder_cat"),
];

/// 0x0F: stops in the debugger if `value` ≠ 0, unless disabled.
const BREAK_POINT: PrimSpec = PrimSpec {
    opcode: 0x0F,
    variants: &[(
        0,
        &[field("value", Kind::Owner(2, Loc::Word(0))), flag("disabled", 4, 0x01)],
    )],
};

/// 0x1C: runs the tree named by an entry of STR# 0x12F.
const RUN_TREE_BY_NAME: PrimSpec = PrimSpec {
    opcode: 0x1C,
    variants: &[(
        0,
        &[
            field("name", Kind::Index1(Loc::Split(&[(4, 0xFF), (2, 0xC0)]))),
            // Always STR# 0x12F (NamedTree) when set; PJSE ignores it.
            field("table", Kind::Hex(Loc::Word(0))).opt(),
            field(
                "strings",
                Kind::Enum(Loc::Bits(2, 0x03), &[(0, "private"), (1, "global"), (2, "semiglobal")]),
            ),
            field(
                "how",
                Kind::Enum(
                    Loc::Byte(5),
                    &[(0, "run"), (1, "run_in_stack_object"), (2, "push"), (3, "push_by_guid")],
                ),
            ),
            flag("skip_global", 2, 0x04),
            flag("skip_semiglobal", 2, 0x08),
            flag("pass_params", 2, 0x20),
            field("args", Kind::Args(&[6, 9, 12])).when(When::Bit(2, 0x10)),
        ],
    )],
};

/// STR# 0xA4 "next object" search types.
const SEARCH_TYPES: Names = &[
    (0x00, "object"),
    (0x01, "person"),
    (0x02, "non_person"),
    (0x03, "multitile_part"),
    (0x04, "object_of_type"),
    (0x05, "neighbor"),
    (0x06, "category_in_param0"),
    (0x07, "neighbor_of_type"),
    (0x08, "same_tile"),
    (0x09, "adjacent_to"),
    (0x0A, "career"),
    (0x0B, "lot"),
    (0x0C, "category_in_temp0"),
    (0x0D, "closest_person"),
    (0x0E, "job_object"),
    (0x0F, "job_object_of_neighbor"),
    (0x10, "vehicle"),
    (0x11, "family_member_neighbor"),
    (0x12, "object_of_type_in_temps"),
    (0x13, "group_member"),
    (0x14, "group_member_reverse"),
    (0x15, "parent"),
    (0x16, "sibling"),
    (0x17, "child"),
    (0x18, "visible_object"),
    (0x19, "object_in_room"),
    (0x1A, "verify_stack_object"),
    (0x1B, "utility_user"),
    (0x1C, "rel_var3_neighbor"),
    (0x1D, "verify_neighbor"),
    (0x1E, "verify_sim"),
    (0x1F, "spouse"),
    (0x20, "owner"),
    (0x21, "hauntable"),
    (0x22, "within_one_tile_of"),
    (0x23, "str_above_temp1"),
    (0x24, "rel_var1_temp1"),
    (0x25, "wants_category"),
    (0x26, "influence"),
    (0x27, "no_relationship"),
    (0x28, "sim"),
    (0x29, "pet"),
    (0x2A, "dog"),
    (0x2B, "large_dog"),
    (0x2C, "small_dog"),
    (0x2D, "cat"),
    (0x2E, "sim_neighbor"),
    (0x2F, "pet_neighbor"),
    (0x30, "dog_neighbor"),
    (0x31, "large_dog_neighbor"),
    (0x32, "small_dog_neighbor"),
    (0x33, "cat_neighbor"),
    (0x34, "jaguar"),
    (0x35, "orangutan"),
    (0x36, "jaguar_neighbor"),
    (0x37, "orangutan_neighbor"),
];

const SET_TO_NEXT_V0: [Field; 4] = [
    field("search", Kind::Enum(Loc::Bits(4, 0x7F), SEARCH_TYPES)),
    field("guid", Kind::Hex(Loc::Dword(0))).when(When::In("search", &[0x04, 0x07])),
    field("near", Kind::Fixed(0x19, Loc::Byte(6))).when(When::In("search", &[0x09, 0x22])),
    // Where the result goes. Maxis nodes set the bit and name the stack object; with the bit
    // clear (`into: none`) the result goes to the stack object directly.
    field("into", Kind::Owner(5, Loc::Byte(7)))
        .when(When::Bit(4, 0x80))
        .implied(DataRef::new(STACK_ID, 0)),
];

/// 0x1F: moves the stack object (or `into`) to the next object of a search. The game reads
/// byte 8 whatever the node version.
const SET_TO_NEXT: PrimSpec = PrimSpec {
    opcode: 0x1F,
    variants: &[(
        0,
        &[
            SET_TO_NEXT_V0[0],
            SET_TO_NEXT_V0[1],
            SET_TO_NEXT_V0[2],
            SET_TO_NEXT_V0[3],
            flag("include_disabled", 8, 0x01),
            // Only objects whose object data field `data_field` equals `data_value`.
            field("data_field", Kind::Num(Loc::Word(9))).when(When::Bit(8, 0x02)),
            field("data_value", Kind::Signed(Loc::Word(11))).when(When::Bit(8, 0x02)),
            // Drops the requirement that object data field 0x6B (tree_table_override_data) is 0.
            flag("include_tree_table_overrides", 8, 0x04),
        ],
    )],
};

/// 0x20: whether `object` has the GUID `guid`.
const TEST_OBJECT_TYPE: PrimSpec = PrimSpec {
    opcode: 0x20,
    variants: &[(
        0,
        &[
            field("object", Kind::Owner(6, Loc::Word(4))),
            field("guid", Kind::Hex(Loc::Dword(0))),
            flag("original_guid", 7, 0x01),
            flag("neighbor_id", 7, 0x02),
            flag("guid_to_temps", 7, 0x04),
        ],
    )],
};

/// Animation speed: a signed byte in 1/32 steps, so 1 is normal speed and a negative speed
/// plays backwards. The game rejects 0.
const SPEED: Field = field("speed", Scaled(Byte(3), 32)).default(32);

/// Animation flags in byte 2 shared by Animate Object, Sim and Overlay. Bit 0x04 makes `anim`
/// a parameter index; bit 0x20 differs.
const fn anim_flags(bit_20: &'static str) -> [Field; 6] {
    [
        flag("flip", 2, 0x01),
        flag("speed_in_temp2", 2, 0x02),
        flag("interruptible", 2, 0x08),
        flag("start_tag_in_temp0", 2, 0x10),
        flag(bit_20, 2, 0x20),
        flag("no_blend_out", 2, 0x40),
    ]
}

const NO_BLEND_IN: Field = flag("no_blend_in", 2, 0x80);
const ANIM: Field = field("anim", Choice(2, 0x04, LITERAL, PARAM, Word(0)));
const EVENT_TREE: Field = field("event_tree", Hex(Word(4))).opt();

/// 0x69: plays an animation from the object's animation table on an object.
const ANIMATE_OBJECT: PrimSpec = PrimSpec {
    opcode: 0x69,
    variants: &[(0, &{
        let f = anim_flags("loop_count_in_temp1");
        [
            ANIM,
            field("object", Owner(6, Word(7))),
            SPEED,
            EVENT_TREE,
            // The game doesn't read the scope; the tree's instance range decides.
            field("event_scope", Enum(Byte(9), SCOPES)).opt(),
            f[0],
            f[1],
            f[2],
            f[3],
            f[4],
            f[5],
            NO_BLEND_IN,
            flag("flip_in_temp3", 10, 0x01),
            // Temp 5 names a Sim whose age picks the animation variant.
            flag("age_sim_in_temp5", 10, 0x02),
            flag("sync", 10, 0x04),
            flag("align_blend_out", 10, 0x08),
            flag("use_tree_owner_anims", 10, 0x20),
            flag("not_hurryable", 10, 0x80),
        ]
    })],
};

/// 0x6A: plays an animation on the Sim running the thread.
const ANIMATE_SIM: PrimSpec = PrimSpec {
    opcode: 0x6A,
    variants: &[(0, &{
        // The game ignores bit 0x20.
        let f = anim_flags("to_idle");
        [
            ANIM,
            field("table", Enum(Byte(6), ANIM_TABLES)),
            SPEED,
            // Percent; 0, negative or above 100 means 100.
            field("weight", Signed(Byte(13))).default(0xFF),
            field("priority", Enum(Byte(12), PRIORITIES)).opt(),
            EVENT_TREE,
            // The game doesn't read the scope; the tree's instance range decides.
            field("event_scope", Enum(Byte(7), SCOPES)).opt(),
            field("ik_object", Owner(9, Word(10))).opt(),
            f[0],
            f[1],
            f[2],
            f[3],
            f[4],
            f[5],
            NO_BLEND_IN,
            flag("flip_in_temp3", 8, 0x01),
            flag("sync", 8, 0x02),
            // Temp 4 in eighth turns.
            flag("rotation_in_temp4", 8, 0x04),
            flag("align_blend_out", 8, 0x08),
            flag("controller_is_source", 8, 0x10),
            flag("not_hurryable", 8, 0x20),
        ]
    })],
};

const fn animate_overlay<const N: usize>(extra: &[Field]) -> [Field; N] {
    let f = anim_flags("loop_count_in_temp1");
    let head = [
        ANIM,
        field("object", Owner(6, Word(7))),
        field("table", Enum(Byte(9), ANIM_TABLES)),
        SPEED,
        field("weight", Signed(Byte(10))).default(0xFF),
        EVENT_TREE,
        // The game doesn't read the scope; the tree's instance range decides.
        field("event_scope", Enum(Byte(14), SCOPES)).opt(),
    ];
    let tail = [
        f[0],
        f[1],
        f[2],
        f[3],
        f[4],
        f[5],
        NO_BLEND_IN,
        flag("flip_in_temp3", 15, 0x01),
        flag("rotation_in_temp4", 15, 0x02),
        flag("age_sim_in_temp5", 15, 0x04),
        flag("ik_object_in_temp6", 15, 0x08),
        flag("sync", 15, 0x10),
        flag("align_blend_out", 15, 0x20),
        flag("use_tree_owner_anims", 15, 0x40),
        flag("controller_is_source", 15, 0x80),
    ];
    let mut out = [ANIM; N];
    let mut i = 0;
    while i < N {
        out[i] = if i < head.len() {
            head[i]
        } else if i < head.len() + extra.len() {
            extra[i - head.len()]
        } else {
            tail[i - head.len() - extra.len()]
        };
        i += 1;
    }
    out
}

/// 0x6B: plays an overlay animation on an object or Sim without waiting. The game converts
/// node version 0 when loading: priority moves from byte 12 to 11.
const ANIMATE_OVERLAY: PrimSpec = PrimSpec {
    opcode: 0x6B,
    variants: &[
        (0, &animate_overlay::<23>(&[field("priority", Num(Byte(12))).opt()])),
        (
            1,
            &animate_overlay::<24>(&[field("priority", Num(Byte(11))).opt(), flag("not_hurryable", 12, 0x01)]),
        ),
    ],
};

/// 0x6C: stops an animation, or a kind of animations, on an object or Sim.
const ANIMATE_STOP: PrimSpec = PrimSpec {
    opcode: 0x6C,
    variants: &[(
        0,
        &[
            field("object", Owner(3, Word(4))),
            field("stop", Enum(Byte(7), STOP_TYPES)).opt(),
            field("anim", Choice(2, 0x04, LITERAL, PARAM, Word(0))).when(When::In("stop", &[0])),
            field("table", Enum(Byte(6), ANIM_TABLES)).when(When::In("stop", &[0])),
            // 0 stops at any priority.
            field("priority", Num(Byte(8))).opt(),
            flag("flip", 2, 0x01),
            flag("blend_out", 2, 0x02),
            flag("flip_in_temp3", 2, 0x08),
            flag("age_sim_in_temp5", 2, 0x10),
            flag("short_blend_out", 2, 0x20),
            flag("both_flips", 2, 0x40),
        ],
    )],
};

const ME_OR_STACK: Names = &[(0, "me"), (1, "stack_object")];

/// String-table scope chosen by two flag bits: low bit global, high bit semi-global.
const STRING_SCOPES: Names = &[(0, "private"), (1, "global"), (2, "semiglobal")];

/// 0x00: waits while the parameter holds a non-zero tick count.
const SLEEP: PrimSpec = PrimSpec {
    opcode: 0x00,
    variants: &[(0, &[field("ticks", Fixed(PARAM, Word(0)))])],
};

/// 0x01: one of the engine's numbered calls; inputs and outputs are in temps.
const GENERIC_SIMS_CALL: PrimSpec = PrimSpec {
    opcode: 0x01,
    variants: &[(0, &[field("call", Enum(Byte(0), GENERIC_CALLS))])],
};

/// 0x03: autonomy: picks an interaction for the given motives.
const FIND_BEST_INTERACTION: PrimSpec = PrimSpec {
    opcode: 0x03,
    variants: &[(
        0,
        &[
            // Bit n is motive n of STR# 0x86.
            field("motives", Hex(Word(0))),
            field("worst_motives", Num(Bits(2, 0xFE))).opt(),
            flag("remaining_from_worst", 2, 0x01),
            flag("room_in_temp0", 3, 0x02),
            flag("include_out_of_world", 3, 0x04),
            flag("nested_only", 3, 0x08),
            flag("current_object_only", 3, 0x10),
            flag("location_from_temp1", 3, 0x20),
        ],
    )],
};

/// 0x07: refreshes graphics, lighting or room score.
const REFRESH: PrimSpec = PrimSpec {
    opcode: 0x07,
    variants: &[(
        0,
        &[
            field("who", Enum(Word(0), REFRESH_WHO)),
            field("what", Enum(Word(2), REFRESH_WHAT)),
        ],
    )],
};

/// 0x08: `into` := a random number in [0, `below`).
const RANDOM: PrimSpec = PrimSpec {
    opcode: 0x08,
    variants: &[(
        0,
        &[field("into", Owner(2, Word(0))), field("below", Owner(6, Word(4)))],
    )],
};

/// 0x0B: distance from Me (or `from`) to the stack object, into a temp.
const DISTANCE: PrimSpec = PrimSpec {
    opcode: 0x0B,
    variants: &[(
        0,
        &[
            field("into", Fixed(TEMP, Word(0))),
            field("from", Owner(3, Word(4))).when(When::Bit(2, 0x01)),
            flag("hundredths", 6, 0x02),
        ],
    )],
};

/// 0x0C: direction from Me (or `from`) to the stack object.
const DIRECTION: PrimSpec = PrimSpec {
    opcode: 0x0C,
    variants: &[(
        0,
        &[
            field("into", Owner(2, Word(0))),
            field("from", Owner(5, Word(6))).when(When::Bit(4, 0x01)),
            flag("not_degrees", 8, 0x02),
        ],
    )],
};

/// 0x0D: pushes an interaction of `owner`'s tree table onto the stack object's queue.
const PUSH_INTERACTION: PrimSpec = PrimSpec {
    opcode: 0x0D,
    variants: &[(
        0,
        &[
            field("interaction", Num(Byte(0))),
            field("interaction_from", Owner(5, Word(6))).when(When::Bit(3, 0x10)),
            flag("found_action", 14, 0x02),
            field("owner", Choice(3, 0x02, PARAM, LOCAL, Byte(1))),
            field("priority", Enum(Byte(2), PUSH_PRIORITIES)),
            field("icon_object", Fixed(LOCAL, Byte(4))).when(When::Bit(3, 0x01)),
            field("link_to", Owner(8, Word(9))).when(When::Bit(3, 0x40)),
            field("id_into", Owner(11, Word(12))).when(When::Bit(3, 0x80)),
            field("icon_index", Num(Byte(15))).opt(),
            flag("use_name", 3, 0x08),
            flag("force_check_tree", 3, 0x20),
            flag("pass_params", 14, 0x01),
            flag("icon_object_in_temp4", 14, 0x04),
            flag("icon_index_in_temp6", 14, 0x08),
        ],
    )],
};

/// 0x0E: finds the best object that implements an object function.
const FIND_BEST_OBJECT: PrimSpec = PrimSpec {
    opcode: 0x0E,
    variants: &[(
        0,
        &[
            field("function", Enum(Byte(0), OBJECT_FUNCTIONS)),
            field("relative_to", Owner(3, Word(4))).when(When::Bit(2, 0x08)),
            flag("outside_only", 2, 0x01),
            flag("inside_only", 2, 0x02),
            flag("in_room_only", 2, 0x04),
            flag("in_line_of_sight", 2, 0x10),
            flag("ignore_lockout", 2, 0x40),
        ],
    )],
};

/// 0x10: finds a free location for an object.
const FIND_LOCATION: PrimSpec = PrimSpec {
    opcode: 0x10,
    variants: &[(
        0,
        &[
            field("behaviour", Enum(Byte(0), LOCATION_BEHAVIOURS)),
            // With this the stack object is placed, starting from the location in the local.
            field("start_at", Fixed(LOCAL, Byte(1))).when(When::Bit(2, 0x01)),
            field("object", Owner(4, Word(5))).when(When::Unset(2, 0x01)),
            field("relative_to", Owner(7, Word(8))).when(When::Unset(2, 0x01)),
            field("slot", Num(Byte(10))).when(When::In("behaviour", &[5, 6, 7, 8])),
            field("facing", Hex(Byte(3))).when(When::Bit(2, 0x08)),
            flag("no_prefer_empty", 2, 0x02),
            flag("user_editable", 2, 0x04),
            flag("level_ground", 2, 0x10),
            flag("empty_border", 2, 0x20),
            flag("in_front_of_reference", 2, 0x40),
            flag("line_of_sight", 2, 0x80),
        ],
    )],
};

/// 0x11: idles for the ticks in the parameter, running queued interactions.
const IDLE_FOR_INPUT: PrimSpec = PrimSpec {
    opcode: 0x11,
    variants: &[(
        0,
        &[
            field("ticks", Fixed(PARAM, Byte(0))),
            field("block_push", Num(Word(2))).opt(),
            flag("sub_queue", 4, 0x01),
        ],
    )],
};

/// 0x12: deletes Me or the stack object.
const REMOVE_OBJECT: PrimSpec = PrimSpec {
    opcode: 0x12,
    variants: &[(
        0,
        &[
            field("object", Enum(Byte(0), ME_OR_STACK)),
            flag("return_immediately", 2, 0x01),
            flag("no_multitile_cleanup", 2, 0x02),
        ],
    )],
};

/// 0x14: runs the tree the stack object's OBJf has for a function.
const RUN_FUNCTIONAL_TREE: PrimSpec = PrimSpec {
    opcode: 0x14,
    variants: &[(
        0,
        &[
            field("function", Enum(Byte(0), OBJECT_FUNCTIONS)),
            flag("change_icon", 2, 0x01),
            flag("pass_params", 2, 0x02),
            flag("check_tree_only", 2, 0x04),
        ],
    )],
};

/// 0x16: turns the Sim.
const TURN_BODY: PrimSpec = PrimSpec {
    opcode: 0x16,
    variants: &[(0, &[field("mode", Enum(Byte(0), TURN_MODES))])],
};

/// 0x17: plays or stops a sound from STR# 0x4132 (index ≥ 10000 global, ≥ 20000 semi-global).
const SOUND_EVENT: PrimSpec = PrimSpec {
    opcode: 0x17,
    variants: &[(
        0,
        &[
            field("sound", Num(Word(0))),
            field("rate", Num(Word(2))).opt(),
            field("volume", Num(Byte(5))).opt(),
            flag("stop", 4, 0x40),
            flag("from_stack_object", 4, 0x02),
            flag("auto_vary", 4, 0x10),
        ],
    )],
};

const RELATIONSHIP_V0: [Field; 6] = [
    field("var", Num(Byte(0))),
    field("pair", Enum(Bits(1, 0x03), RELATIONSHIP_PAIRS)),
    field("value", Owner(4, Word(6))),
    // Set: relationship := value; clear: value := relationship.
    flag("write", 1, 0x04),
    flag("fail_if_too_small", 2, 0x01),
    flag("neighbor_ids", 2, 0x02),
];

/// 0x1A: reads or writes a relationship variable.
const RELATIONSHIP: PrimSpec = PrimSpec {
    opcode: 0x1A,
    variants: &[
        (0, &RELATIONSHIP_V0),
        (
            1,
            &[
                field("var", Num(Byte(0))),
                field("from", Owner(2, Word(3))),
                field("to", Owner(5, Word(6))),
                field("value", Owner(8, Word(9))),
                flag("write", 1, 0x04),
                flag("fail_if_too_small", 1, 0x01),
                flag("neighbor_ids", 1, 0x02),
                flag("no_check_to", 1, 0x08),
            ],
        ),
    ],
};

/// 0x1B: routes to a position relative to the stack object.
const GO_TO_RELATIVE: PrimSpec = PrimSpec {
    opcode: 0x1B,
    variants: &[(
        0,
        &[
            field("location", Enum(Byte(2), RELATIVE_LOCATIONS)),
            field("direction", Enum(Byte(3), RELATIVE_DIRECTIONS)),
            flag("no_failure_trees", 6, 0x02),
            flag("allow_different_altitudes", 6, 0x04),
        ],
    )],
};

/// 0x1D: sets how fast one of my motives changes per hour.
const SET_MOTIVE_CHANGE: PrimSpec = PrimSpec {
    opcode: 0x1D,
    variants: &[(
        0,
        &[
            flag("clear_all", 3, 0x01),
            field("motive", Enum(Byte(2), MOTIVES)).when(When::Unset(3, 0x01)),
            field("per_hour", Owner(0, Word(4))).when(When::Unset(3, 0x01)),
            field("stop_at", Owner(1, Word(6))).when(When::Unset(3, 0x01)),
            flag("auto_clear", 3, 0x02),
        ],
    )],
};

/// 0x1E: runs a found action.
const GOSUB_ACTION: PrimSpec = PrimSpec {
    opcode: 0x1E,
    variants: &[(0, &[field("action", Enum(Byte(0), GOSUB_ACTIONS))])],
};

/// 0x21: the five worst motives into temps 0–4.
const FIND_WORST_MOTIVES: PrimSpec = PrimSpec {
    opcode: 0x21,
    variants: &[(
        0,
        &[
            field("whose", Enum(Word(4), MOTIVE_OWNERS)),
            field("kind", Enum(Word(6), MOTIVE_KINDS)),
        ],
    )],
};

/// 0x22: effects on UI controls.
const UI_EFFECT: PrimSpec = PrimSpec {
    opcode: 0x22,
    variants: &[(
        0,
        &[
            field("type", Enum(Byte(0), UI_EFFECTS)),
            field("window", Num(Word(1))).when(When::NotIn("type", &[8])),
            field("window_strings", Enum(Bits(5, 0x03), STRING_SCOPES)).when(When::NotIn("type", &[8])),
            field("effect", Num(Word(3))).when(When::NotIn("type", &[5, 6, 7, 8])),
            field("effect_strings", Enum(Bits(5, 0x0C), STRING_SCOPES)).when(When::NotIn("type", &[5, 6, 7, 8])),
            field("start", Num(Word(6))).when(When::In("type", &[3])),
            field("event_tree", Hex(Word(8))).when(When::In("type", &[4, 8])),
            field("event_scope", Enum(Byte(10), SCOPES)).when(When::In("type", &[4, 8])),
            field("tns", Owner(13, Word(11))).when(When::In("type", &[8])),
        ],
    )],
};

/// 0x23: moves the camera.
const CAMERA_CONTROL: PrimSpec = PrimSpec {
    opcode: 0x23,
    variants: &[(
        0,
        &[
            field("zoom", Enum(Byte(3), &[(1, "far"), (2, "mid"), (3, "near")])).opt(),
            field("timeout", Num(Word(0))).opt(),
            flag("timeout_in_temp0", 4, 0x20),
            flag("stack_object_visible", 4, 0x01),
            flag("center", 4, 0x08),
            flag("no_slow_down", 4, 0x40),
        ],
    )],
};

/// Dialog fields other than the message and the third button, which move with the node
/// version.
const DIALOG_COMMON: [Field; 20] = [
    field("type", Enum(Byte(5), DIALOG_TYPES)),
    // String indices are into STR# 0x12D.
    field("title", Index1(Byte(6))),
    field("button1", Index1(Byte(3))).opt(),
    field("button2", Index1(Byte(4))).opt(),
    field("icon", Enum(Bits(7, 0x0E), ICON_TYPES)),
    field("icon_index", Num(Byte(1))).opt(),
    field("result_temp", Num(Bits(7, 0x70))).opt(),
    field("tns_style", Enum(Byte(12), TNS_STYLES)).opt(),
    field("tns_priority", Num(Byte(9))).opt(),
    field("timeout", Num(Byte(10))).opt(),
    field("first_local", Num(Byte(11))).opt(),
    flag("no_wait", 7, 0x01),
    flag("no_block", 7, 0x80),
    flag("semiglobal_strings", 8, 0x01),
    flag("global_strings", 8, 0x40),
    flag("message_from_temp", 8, 0x02),
    flag("button1_from_temp", 8, 0x04),
    flag("button2_from_temp", 8, 0x08),
    flag("title_from_temp", 8, 0x10),
    flag("button3_from_temp", 8, 0x20),
];

const fn dialog(message: Field, button3: Field) -> [Field; 22] {
    let c = DIALOG_COMMON;
    [
        c[0], message, c[1], c[2], c[3], button3, c[4], c[5], c[6], c[7], c[8], c[9], c[10], c[11], c[12], c[13],
        c[14], c[15], c[16], c[17], c[18], c[19],
    ]
}

const DIALOG_V0: [Field; 22] = dialog(
    field("message", Index1(Byte(2))),
    field("button3", Index1(Byte(0))).opt(),
);

const DIALOG_V1: [Field; 22] = dialog(
    field("message", Index1(Word(13))),
    field("button3", Index1(Split(&[(0, 0xFF), (2, 0xFF)]))).opt(),
);

/// 0x24: shows a dialog or notification.
const DIALOG: PrimSpec = PrimSpec {
    opcode: 0x24,
    variants: &[(0, &DIALOG_V0), (1, &DIALOG_V1)],
};

/// 0x25: whether Me is interacting with the stack object.
const TEST_INTERACTING_WITH: PrimSpec = PrimSpec {
    opcode: 0x25,
    variants: &[(0, &[])],
};

/// 0x2A: creates an object; the new object becomes the stack object.
const CREATE_OBJECT: PrimSpec = PrimSpec {
    opcode: 0x2A,
    variants: &[(
        0,
        &[
            field("guid", Hex(Dword(0))),
            field("place", Enum(Byte(4), CREATE_WHERE)),
            field("slot", Num(Byte(9))).when(When::In("place", &[4, 10])),
            field("near", Fixed(LOCAL, Byte(6))).when(When::In("place", &[8, 9])),
            field("how", Enum(Bits(5, 0x03), CREATE_HOW)),
            flag("neighbor_in_stack_object", 5, 0x04),
            flag("fail_if_occupied", 5, 0x08),
            flag("pass_temp0", 5, 0x10),
            flag("guid_from_temp_token", 5, 0x40),
            flag("guid_in_temps", 5, 0x80),
            flag("move_in_new_sim", 10, 0x01),
            flag("copy_materials_from_temp5", 10, 0x02),
        ],
    )],
};

/// 0x2D: routes to a routing slot of the stack object.
const GO_TO_ROUTING_SLOT: PrimSpec = PrimSpec {
    opcode: 0x2D,
    variants: &[(
        0,
        &[
            field("slot", Num(Word(0))),
            field(
                "slot_kind",
                Enum(Word(2), &[(0, "param"), (1, "literal"), (2, "global"), (3, "local")]),
            ),
            flag("slot_in_temp", 4, 0x02),
            flag("no_failure_trees", 4, 0x01),
            flag("ignore_footprint", 4, 0x04),
            flag("allow_different_altitudes", 4, 0x08),
        ],
    )],
};

/// 0x2E: snaps the stack object (or Me) to a slot.
const SNAP: PrimSpec = PrimSpec {
    opcode: 0x2E,
    variants: &[(
        0,
        &[
            field("type", Enum(Word(2), SNAP_TYPES)),
            field("slot", Num(Word(0))),
            field("slot_from_temp1", Num(Word(8))).opt(),
            flag("slot_in_temp0", 4, 0x08),
            flag("ask_to_move", 4, 0x02),
            flag("test_only", 4, 0x10),
        ],
    )],
};

/// 0x30: stops every sound of Me or the stack object.
const STOP_ALL_SOUNDS: PrimSpec = PrimSpec {
    opcode: 0x30,
    variants: &[(0, &[field("object", Enum(Word(0), ME_OR_STACK))])],
};

/// 0x31: wakes the stack object's thread out of Idle for Input.
const NOTIFY_OUT_OF_IDLE: PrimSpec = PrimSpec {
    opcode: 0x31,
    variants: &[(0, &[])],
};

/// Action String fields for node versions 1 and up, apart from the string index (which moves
/// to a word in version 2) and the sub-queue flag (version 3).
const ACTION_STRING_COMMON: [Field; 12] = [
    // 0: string mode; anything else: icon mode.
    field("icon_mode", Num(Byte(9))),
    flag("string_in_temp0", 2, 0x10).when(When::In("icon_mode", &[0])),
    flag("global_strings", 2, 0x04).when(When::In("icon_mode", &[0])),
    flag("semiglobal_strings", 2, 0x08).when(When::In("icon_mode", &[0])),
    field("icon", Num(Byte(10))).when(When::NotIn("icon_mode", &[0])),
    field("icon_object", Owner(11, Word(12))).when(When::NotIn("icon_mode", &[0])),
    field("outfit_guid", Hex(Dword(5))).when(When::NotIn("icon_mode", &[0])),
    flag("icon_in_temp1", 2, 0x80).when(When::NotIn("icon_mode", &[0])),
    flag("thumbnail", 2, 0x20).when(When::NotIn("icon_mode", &[0])),
    flag("guid_in_temps", 2, 0x40).when(When::NotIn("icon_mode", &[0])),
    flag("disabled", 3, 0x01),
    flag("disabled_here", 3, 0x02),
];

const fn action_string<const N: usize>(string: Field, versioned: usize, extra: Option<Field>) -> [Field; N] {
    let c = ACTION_STRING_COMMON;
    let mut out = [c[0]; N];
    out[1] = string;
    let mut i = 1;
    while i < versioned {
        out[i + 1] = c[i];
        i += 1;
    }
    if let Some(f) = extra {
        out[N - 1] = f;
    }
    out
}

/// STR# 0x12E entry.
const ACTION_STRING_INDEX8: Field = field("string", Index1(Byte(4))).when(When::In("icon_mode", &[0]));
const ACTION_STRING_INDEX16: Field = field("string", Index1(Word(14))).when(When::In("icon_mode", &[0]));

const ACTION_STRING_V0: [Field; 11] = action_string(ACTION_STRING_INDEX8, 10, None);
const ACTION_STRING_V1: [Field; 13] = action_string(ACTION_STRING_INDEX8, 12, None);
const ACTION_STRING_V2: [Field; 13] = action_string(ACTION_STRING_INDEX16, 12, None);
const ACTION_STRING_V3: [Field; 14] = action_string(ACTION_STRING_INDEX16, 12, Some(flag("sub_queue", 3, 0x10)));

/// 0x32: sets the current interaction's name or icon.
const ACTION_STRING: PrimSpec = PrimSpec {
    opcode: 0x32,
    variants: &[
        (0, &ACTION_STRING_V0),
        (1, &ACTION_STRING_V1),
        (2, &ACTION_STRING_V2),
        (3, &ACTION_STRING_V3),
    ],
};

/// 0x6D: changes a material on an object.
const CHANGE_MATERIAL: PrimSpec = PrimSpec {
    opcode: 0x6D,
    variants: &[(
        0,
        &[
            field("object", Owner(5, Word(6))),
            // STR# 0x88 entry.
            field("material", Num(Word(0))),
            // STR# 0x87 entry; negative for the whole model.
            field("mesh_group", Signed(Word(3))),
            field("source", Owner(8, Word(9))).opt(),
            flag("mesh_from_source", 2, 0x01),
            flag("global_material", 2, 0x02),
            flag("semiglobal_material", 2, 0x04),
            flag("material_from_source", 2, 0x08),
            flag("material_in_temp0", 2, 0x10),
            flag("mesh_in_temp1", 2, 0x20),
            flag("global_mesh", 2, 0x40),
            flag("semiglobal_mesh", 2, 0x80),
            flag("moving_texture", 13, 0x01),
            flag("screenshot", 13, 0x02),
        ],
    )],
};

const LOOK_AT_COMMON: [Field; 13] = [
    flag("camera", 0, 0x80),
    field("target", Owner(1, Word(2))).when(When::Unset(0, 0x80)),
    field("slot", Num(Byte(8))).opt(),
    field("slot_type", Num(Byte(14))).opt(),
    field("event_tree", Hex(Word(9))).opt(),
    field("event_scope", Enum(Byte(11), SCOPES)).opt(),
    flag("stop", 0, 0x01),
    flag("no_early_exit", 0, 0x02),
    flag("include_spine", 0, 0x04),
    flag("speed_in_temp1", 0, 0x08),
    flag("duration_in_temp0", 0, 0x10),
    flag("ignore_room", 0, 0x20),
    flag("ignore_frustum", 0, 0x40),
];

const fn look_at<const N: usize>(extra: &[Field]) -> [Field; N] {
    let mut out = [LOOK_AT_COMMON[0]; N];
    let mut i = 0;
    while i < N {
        out[i] = if i < LOOK_AT_COMMON.len() {
            LOOK_AT_COMMON[i]
        } else {
            extra[i - LOOK_AT_COMMON.len()]
        };
        i += 1;
    }
    out
}

const LOOK_AT_V0: [Field; 14] = look_at(&[field("speed", Num(Byte(4)))]);
const LOOK_AT_V1: [Field; 18] = look_at(&[
    // Degrees per second, halved.
    field("toward_speed", Num(Byte(4))),
    field("away_speed", Num(Byte(5))),
    flag("toward_speed_in_temp1", 15, 0x02),
    flag("away_speed_in_temp2", 15, 0x01),
    flag("not_hurryable", 15, 0x04),
]);

/// 0x6E: makes a Sim look at something.
const LOOK_AT: PrimSpec = PrimSpec {
    opcode: 0x6E,
    variants: &[(0, &LOOK_AT_V0), (1, &LOOK_AT_V1)],
};

/// 0x6F: fades a light on an object.
const CHANGE_LIGHT: PrimSpec = PrimSpec {
    opcode: 0x6F,
    variants: &[(
        0,
        &[
            field("object", Owner(2, Word(3))),
            // STR# 0x8E entry; 255 for every light on the object.
            field("light", Num(Byte(8))),
            field("intensity", Num(Byte(7))),
            field("fade_ticks", Num(Word(5))),
            flag("fade_in_temp1", 1, 0x01),
            flag("intensity_in_temp0", 1, 0x02),
        ],
    )],
};

/// 0x70: starts or stops a visual effect.
const EFFECT: PrimSpec = PrimSpec {
    opcode: 0x70,
    variants: &[(
        0,
        &[
            field("type", Enum(Byte(0), EFFECT_TYPES)),
            field("object", Owner(1, Word(2))),
            // STR# 0x8F entry; 255 for the default.
            field("effect", Num(Byte(4))),
            field("slot", Num(Byte(6))).opt(),
            field("slot_type", Num(Byte(9))).opt(),
            field("icon", Owner(12, Word(13))).opt(),
            field("icon_sheet", Num(Byte(15))).opt(),
            flag("global_effect", 10, 0x01),
            flag("semiglobal_effect", 10, 0x02),
            flag("icon_object", 10, 0x04),
            flag("icon_neighbor", 10, 0x10),
            flag("icon_conversation", 10, 0x20),
            flag("effect_id_in_temp1", 10, 0x40),
            flag("priority", 10, 0x80),
            flag("icon_guid_in_temps", 11, 0x04),
            flag("model_in_temp6", 11, 0x08),
            flag("icon_in_temp6", 11, 0x10),
        ],
    )],
};

/// 0x71: puts an object into another object's slot.
const SNAP_INTO: PrimSpec = PrimSpec {
    opcode: 0x71,
    variants: &[(
        0,
        &[
            field("object", Owner(0, Word(1))),
            field("into", Owner(3, Word(4))),
            field("slot", Num(Byte(6))),
            flag("slot_in_temp0", 9, 0x01),
            flag("test_only", 9, 0x02),
            flag("reset_root_bones", 9, 0x04),
        ],
    )],
};

/// 0x72: pushes or pops a set of locomotion animations.
const LOCOMOTION_ANIMS: PrimSpec = PrimSpec {
    opcode: 0x72,
    variants: &[(
        0,
        &[
            // 0 pops all, 1 pops one; n ≥ 2 pushes entry n − 2 of STR# 0x84.
            field("op", Enum(Word(0), &[(0, "pop_all"), (1, "pop")])),
            flag("global_strings", 2, 0x04),
            flag("semiglobal_strings", 2, 0x02),
        ],
    )],
};

/// 0x73: debugging aids; `print` writes STR# 0x132 entry `string` with up to four values.
const DEBUG: PrimSpec = PrimSpec {
    opcode: 0x73,
    variants: &[(
        0,
        &[
            field("type", Enum(Byte(13), DEBUG_TYPES)),
            field("string", Num(Byte(12))),
            field("args", Args(&[0, 3, 6, 9])).when(When::In("type", &[0])),
            flag("global_strings", 14, 0x04),
            flag("semiglobal_strings", 14, 0x02),
        ],
    )],
};

/// 0x74: picks up or puts down an object.
const REACH_PUT: PrimSpec = PrimSpec {
    opcode: 0x74,
    variants: &[(
        0,
        &[
            field(
                "mode",
                Enum(Byte(10), &[(0, "pick_up"), (1, "drop_on_floor"), (2, "drop_onto")]),
            ),
            field("object", Owner(3, Word(4))),
            field("slot", Num(Byte(6))),
            // STR# 0x86 and 0x81 entries; −1 for none.
            field("object_anim", Signed(Word(13))),
            field("grasp_anim", Signed(Word(11))),
            flag("slot_in_temp0", 9, 0x01),
            flag("handedness_in_temp3", 9, 0x02),
            flag("age_specific_anim", 9, 0x04),
        ],
    )],
};

/// 0x75: changes the Sim's age.
const AGE: PrimSpec = PrimSpec {
    opcode: 0x75,
    variants: &[(0, &[field("age", Enum(Byte(0), AGES)), flag("age_in_temp0", 1, 0x01)])],
};

const ARRAY_OPS: Names = &[
    (0x00, "clear"),
    (0x01, "get_size"),
    (0x02, "set_size"),
    (0x03, "set_all"),
    (0x04, "unshift"),
    (0x05, "push"),
    (0x06, "insert"),
    (0x07, "shift"),
    (0x08, "pop"),
    (0x09, "remove"),
    (0x0A, "set_to_next"),
    (0x0B, "swap"),
    (0x0C, "sort_descending"),
    (0x0D, "sort_ascending"),
];

/// 0x76: operates on an object array (names in STR# 0x118).
const ARRAY_OP: PrimSpec = PrimSpec {
    opcode: 0x76,
    variants: &[(
        0,
        &[
            field("op", Enum(Byte(1), ARRAY_OPS)),
            field("array", Num(Word(3))),
            field("of", Enum(Byte(2), &[(0, "me"), (2, "stack_object")])),
            field("value", Owner(5, Word(6))).when(When::NotIn("op", &[0, 12, 13])),
            field("index", Owner(8, Word(9))).when(When::In("op", &[6, 9, 10, 11])),
        ],
    )],
};

const MESSAGE_GROUPS: Names = &[
    (0, "selectable_sims"),
    (1, "selectable_and_neighbors"),
    (2, "selectable_and_npcs"),
    (3, "neighbors"),
    (4, "npcs"),
    (5, "all_sims"),
    (6, "objects"),
    (7, "everything"),
];

/// 0x77: runs the message handlers of other objects.
const MESSAGE: PrimSpec = PrimSpec {
    opcode: 0x77,
    variants: &[(
        0,
        &[
            field("message", Owner(15, Word(1))),
            field("to", Owner(5, Word(6))).when(When::Bit(4, 0x04)),
            field("group", Enum(Byte(3), MESSAGE_GROUPS)).when(When::Unset(4, 0x04)),
            field(
                "area",
                Enum(
                    Byte(0),
                    &[(0, "room"), (1, "level"), (2, "lot"), (3, "inside"), (4, "outside")],
                ),
            ),
            field("room_of", Owner(5, Word(6))).when(When::Bit(4, 0x01)),
            field("priority", Num(Byte(8))).opt(),
            field("data1", Owner(9, Word(10))).opt(),
            field("data2", Owner(12, Word(13))).opt(),
        ],
    )],
};

/// 0x78: whether the line between two slots is clear; result in temp 0.
const RAY_TRACE: PrimSpec = PrimSpec {
    opcode: 0x78,
    variants: &[(
        0,
        &[
            field("from", Owner(1, Word(2))),
            field("from_slot_type", Num(Byte(4))),
            field("from_slot", Num(Byte(5))),
            field("to", Owner(8, Word(9))),
            field("to_slot_type", Num(Byte(11))),
            field("to_slot", Num(Byte(12))),
            flag("ignore_windows", 15, 0x01),
        ],
    )],
};

/// 0x79: changes a Sim's outfit.
const CHANGE_OUTFIT: PrimSpec = PrimSpec {
    opcode: 0x79,
    variants: &[(
        0,
        &[
            field("sim", Owner(9, Word(10))),
            field("outfit", Enum(Byte(8), OUTFITS)),
            field("index", Owner(1, Word(2))).when(When::Bit(0, 0x04)),
            field("guid", Hex(Dword(4))).when(When::Bit(0, 0x02)),
            flag("from_stack_object", 0, 0x01),
            flag("guid_in_temps", 0, 0x40),
            flag("save", 0, 0x08),
            flag("rebuild", 0, 0x10),
            flag("clear_guids", 0, 0x20),
        ],
    )],
};

/// 0x7A: starts, changes or deletes a timer that runs an event tree.
const ON_TIMER: PrimSpec = PrimSpec {
    opcode: 0x7A,
    variants: &[(
        0,
        &[
            field("op", Enum(Byte(15), &[(0, "start"), (1, "modify"), (2, "delete")])),
            field("ticks", Num(Word(0))),
            field("event_tree", Hex(Word(3))),
            field("event_scope", Enum(Byte(14), SCOPES)),
            field("args", Args(&[6, 9, 12])).when(When::Unset(5, 0x01)),
            flag("pass_params", 5, 0x01),
            flag("looping", 5, 0x02),
            flag("reset_ticks", 5, 0x04),
            flag("ticks_in_temp1", 5, 0x08),
        ],
    )],
};

/// 0x7B: plays a cinematic from STR# 0x97.
const CINEMATIC: PrimSpec = PrimSpec {
    opcode: 0x7B,
    variants: &[(
        0,
        &[
            field("scene", Num(Word(0))),
            field("scene_from", Owner(6, Word(7))).when(When::Bit(5, 0x10)),
            field("array", Owner(9, Word(10))),
            flag("flip", 5, 0x01),
            flag("flip_in_temp0", 5, 0x02),
            flag("start_now", 5, 0x04),
            flag("whole_house", 5, 0x08),
            flag("global_strings", 5, 0x20),
            flag("semiglobal_strings", 5, 0x40),
        ],
    )],
};

/// 0x7C: satisfies a want of a Sim.
const WANT_SATISFY: PrimSpec = PrimSpec {
    opcode: 0x7C,
    variants: &[(
        0,
        &[
            field("sim", Owner(7, Word(8))),
            field("want", Hex(Dword(3))),
            field("level", Owner(10, Word(11))).opt(),
        ],
    )],
};

/// 0x7D: a stub in the UC executable; always takes the false exit.
const FOLLOW_SIM: PrimSpec = PrimSpec {
    opcode: 0x7D,
    variants: &[(
        0,
        &[
            field("target", Owner(0, Word(1))),
            field("array", Num(Word(3))),
            field("of", Enum(Byte(5), ME_OR_STACK)),
        ],
    )],
};

/// 0x7E: runs a Lua script named by an entry of a STR# (or defined in an objLua resource).
const LUA: PrimSpec = PrimSpec {
    opcode: 0x7E,
    variants: &[(
        0,
        &[
            field("script", Index1(Word(2))),
            field("table", Hex(Word(0))),
            field("args", Args(&[6, 9, 12])).when(When::Bit(4, 0x08)),
            flag("in_objlua", 4, 0x01),
            flag("private_strings", 4, 0x02),
            flag("semiglobal_strings", 4, 0x04),
        ],
    )],
};

const ALTER_BUDGET_V0: [Field; 6] = [
    field("type", Enum(Byte(6), EXPENSE_TYPES)),
    field("amount", Mode(0, 1, Word(2))),
    // 0 means 1.
    field("multiplier", Num(Word(7))).opt(),
    flag("multiplier_in_temp2", 4, 0x04),
    // Negates the amount: a positive amount is spent, and with this flag earned.
    flag("earn", 4, 0x02),
    flag("test_only", 4, 0x01),
];

/// 0x19: adds to or takes from the family's funds.
const ALTER_BUDGET: PrimSpec = PrimSpec {
    opcode: 0x19,
    variants: &[
        (0, &ALTER_BUDGET_V0),
        (
            1,
            &[
                ALTER_BUDGET_V0[0],
                ALTER_BUDGET_V0[1],
                ALTER_BUDGET_V0[2],
                ALTER_BUDGET_V0[3],
                ALTER_BUDGET_V0[4],
                ALTER_BUDGET_V0[5],
                // The amount is temp 2 × 10,000 + temp 3.
                flag("amount_in_temps", 4, 0x08),
            ],
        ),
    ],
};

/// 0x13: creates a Sim, optionally as the child of two others.
const MAKE_NEW_CHARACTER: PrimSpec = PrimSpec {
    opcode: 0x13,
    variants: &[(
        0,
        &[
            // Skin, age and gender come from these locals unless `skin` is local 0 or 255.
            field("skin", Fixed(LOCAL, Byte(0))),
            field("age", Fixed(LOCAL, Byte(1))).when(When::NotIn("skin", &[0, 0xFF])),
            field("gender", Fixed(LOCAL, Byte(2))).when(When::NotIn("skin", &[0, 0xFF])),
            field("parent1", Owner(6, Word(7))).when(When::Bit(9, 0x01)),
            field("parent2", Owner(3, Word(4))).when(When::Bit(9, 0x01)),
            field("thumbnail_outfit", Owner(10, Word(11))).when(When::Bit(9, 0x40)),
            flag("parent1_is_neighbor", 9, 0x02),
            flag("parent2_is_neighbor", 9, 0x04),
            flag("guid_in_temps", 9, 0x08),
            flag("from_temp_token", 9, 0x10),
            flag("from_bin", 9, 0x20),
            flag("thumbnail_in_temps", 9, 0x80),
        ],
    )],
};

/// Bits of the Manage Inventory option byte (byte 0), which node version 0 lays out
/// differently.
struct InventoryBits {
    inventory: u8,
    counted: u8,
    visible: u8,
    memory: u8,
}

const COUNTED_BY_GUID: &[u32] = &[0x00, 0x02, 0x04, 0x06, 0x07, 0x0A];
const SINGULAR_BY_GUID: &[u32] = &[0x00, 0x02, 0x03];
const COUNTED_INDEX: &[u32] = &[0x01, 0x03, 0x05, 0x06, 0x08, 0x09, 0x0B];
const SINGULAR_INDEX: &[u32] = &[0x01, 0x03, 0x04, 0x05, 0x06, 0x0C, 0x11, 0x12];
const COUNTED_COUNT: &[u32] = &[0x00, 0x01, 0x02, 0x03, 0x0A];
const SINGULAR_COUNT: &[u32] = &[0x0A, 0x0D];
const COUNTED_CATEGORY: &[u32] = &[0x00, 0x02, 0x04, 0x06, 0x07, 0x09, 0x0A, 0x0B];
const SINGULAR_CATEGORY: &[u32] = &[0x00, 0x02, 0x03, 0x0B, 0x0C, 0x0D, 0x10, 0x12, 0x13];
/// Singular operations that don't use an inventory.
const SINGULAR_NO_INVENTORY: &[u32] = &[0x07, 0x08, 0x09];

/// Operations that work on a token category.
const HAS_CATEGORY: When = When::Any(&[
    When::In("counted_op", COUNTED_CATEGORY),
    When::In("op", SINGULAR_CATEGORY),
]);

const fn inventory(bits: InventoryBits, category: When) -> [Field; 16] {
    [
        // Counted tokens have their own operation list; giving `counted_op` sets the bit.
        field("counted_op", Enum(Byte(4), COUNTED_OPS)).when(When::Bit(0, bits.counted)),
        field("op", Enum(Byte(4), SINGULAR_OPS)).when(When::Unset(0, bits.counted)),
        field("inventory", Enum(Bits(0, bits.inventory), INVENTORY_TYPES)).when(When::Any(&[
            When::NotIn("counted_op", &[]),
            When::NotIn("op", SINGULAR_NO_INVENTORY),
        ])),
        field("id", Owner(1, Word(2))).when(When::In("inventory", &[1, 2, 3])),
        // 0 is the stack object's GUID.
        field("guid", Hex(Dword(5))).when(When::Any(&[
            When::In("counted_op", COUNTED_BY_GUID),
            When::In("op", SINGULAR_BY_GUID),
        ])),
        field("index", Owner(10, Word(11))).when(When::Any(&[
            When::In("counted_op", COUNTED_INDEX),
            When::In("op", SINGULAR_INDEX),
        ])),
        field("token_index", Owner(6, Word(7))).when(When::In("op", &[0x0E, 0x0F])),
        field("property", Owner(10, Word(11))).when(When::In("op", &[0x07, 0x08, 0x0E, 0x0F])),
        field("value", Owner(13, Word(14))).when(When::In("op", &[0x04, 0x05, 0x07, 0x08, 0x0E, 0x0F])),
        field("count", Owner(13, Word(14))).when(When::Any(&[
            When::In("counted_op", COUNTED_COUNT),
            When::In("op", SINGULAR_COUNT),
        ])),
        field("from_inventory", Enum(Bits(6, 0x07), INVENTORY_TYPES))
            .when(When::Any(&[When::In("counted_op", &[0x0B]), When::In("op", &[0x12])])),
        field("from_id", Owner(13, Word(14))).when(When::In("from_inventory", &[1, 2, 3])),
        // Node versions below 2 have no category byte; the game uses 0x0C there.
        field("category", Hex(Byte(9))).when(category),
        flag("visible", 0, bits.visible).when(HAS_CATEGORY),
        flag("memory", 0, bits.memory).when(HAS_CATEGORY),
        flag("reversed", 0, 0x80).when(When::In("op", &[0x03, 0x0C])),
    ]
}

/// Never holds.
const NEVER: When = When::In("op", &[]);

const MANAGE_INVENTORY_V0: [Field; 16] = inventory(
    InventoryBits {
        inventory: 0x03,
        counted: 0x04,
        visible: 0x08,
        memory: 0x10,
    },
    NEVER,
);
const MANAGE_INVENTORY_V1: [Field; 16] = inventory(
    InventoryBits {
        inventory: 0x07,
        counted: 0x08,
        visible: 0x10,
        memory: 0x20,
    },
    NEVER,
);
const MANAGE_INVENTORY_V2: [Field; 16] = inventory(
    InventoryBits {
        inventory: 0x07,
        counted: 0x08,
        visible: 0x10,
        memory: 0x20,
    },
    HAS_CATEGORY,
);

/// 0x33: operations on inventory tokens.
const MANAGE_INVENTORY: PrimSpec = PrimSpec {
    opcode: 0x33,
    variants: &[
        (0, &MANAGE_INVENTORY_V0),
        (1, &MANAGE_INVENTORY_V1),
        (2, &MANAGE_INVENTORY_V2),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cursor::Cursor;
    use crate::prim::Prim;

    /// xorshift, so the test needs no dependency and stays deterministic.
    fn bytes(seed: &mut u64) -> [u8; 16] {
        let mut out = [0; 16];
        for b in &mut out {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            *b = *seed as u8;
        }
        out
    }

    #[test]
    fn names_are_unique_per_variant() {
        for spec in SPECS {
            for (_, fields) in spec.variants {
                let mut names: Vec<_> = fields.iter().map(|f| f.name).collect();
                names.sort();
                names.dedup();
                assert_eq!(names.len(), fields.len(), "0x{:02X}", spec.opcode);
            }
        }
    }

    #[test]
    fn random_operands_round_trip() {
        let mut seed = 0x9E37_79B9_7F4A_7C15;
        for spec in SPECS {
            let mut raw = 0;
            for version in 0..3 {
                for _ in 0..2000 {
                    let mut ops = bytes(&mut seed);
                    // Sparse operands exercise absent fields and zero defaults too.
                    if seed % 3 == 0 {
                        let keep = bytes(&mut seed);
                        for (o, k) in ops.iter_mut().zip(keep) {
                            *o &= k & (k >> 1);
                        }
                    }
                    let prim = Prim::decode(spec, version, &ops);
                    let mask = prim.unused_mask();
                    let mut encoded = prim.encode();
                    for i in 0..16 {
                        encoded[i] |= ops[i] & mask[i];
                    }
                    // Non-canonical operands print raw; see `Form::decode`.
                    if encoded != ops {
                        raw += 1;
                        continue;
                    }
                    let text = prim.args(crate::symbols::Context::empty());
                    let mut c = Cursor::new(&text);
                    let parsed = Prim::parse(&mut c, spec, version).unwrap_or_else(|e| panic!("{text}: {e}"));
                    assert_eq!(parsed, prim, "0x{:02X} v{version}: {text}", spec.opcode);
                }
            }
            // Only a mode byte (`alter_budget`) has non-canonical values, and most values of a
            // random byte are; everything else must always decode.
            let has_mode = spec
                .variants
                .iter()
                .any(|(_, fields)| fields.iter().any(|f| matches!(f.kind, Kind::Mode(..))));
            assert!(
                raw == 0 || has_mode && raw < 3 * 2000,
                "0x{:02X}: {raw} random operands don't decode",
                spec.opcode
            );
        }
    }
}
