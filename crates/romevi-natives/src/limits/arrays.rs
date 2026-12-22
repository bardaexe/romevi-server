// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! More unchecked indexes, found by the second scan of every allowed native (one that follows
//! the first argument, unscaled indexes, arguments passed on the stack and calls the game
//! jumps to). Each is held to the array's real size, read from the game's own code as in
//! [`super::indexes`]. The evidence per family is in `docs/design/NATIVES-TRACED.md`, batch 42
//! (the content location groups and the atmosphere parameter: batch 44, found once the scan also
//! followed conditional jumps out of a function; the rotation orders: batch 56, found by the
//! table's other users once the attach native's was read).

use super::Limit;
use super::indexes::index;

/// Bits in one 32-bit word of a bit set whose next field starts right after it.
const WORD_BITS: f64 = 32.0;

/// An elevator's floor bits: `+0x3C20C30`/`+0x3C20B90` set and clear bit `floor` of the set
/// at `+0x80` of the elevator, whose word count (`+0x88`) is only known at run time; the first
/// word is there whenever the set is.
const FLOOR: &str = "an elevator's floors are a bit set the game sizes at run time, and it \
                     changes the bit given without checking it; the first 32 are always there";

/// A location group's tag bits: `+0x2F6BE80` sets bit `tagBit` at `+0x68` of the group's value,
/// which is `+8` into a 0x78-byte entry (`+0x60BF10`): the value ends at `+0x70`.
const TAG_BITS: f64 = 64.0;
const TAG: &str = "a location group has 64 tag bits, and the game changes the one given without \
                   checking it";

/// A compound's flag words: script state bits at `+0` (`+0x2AFA6E0`), state flags at `+4`
/// (`+0x2AFA750`, next field `+8`), map location flags at `+0x20` (`+0x2AFA960`) and attribute
/// flags at `+0x24` (`+0x2AFAA00`; read and cleared as one word by `+0x2AFAA40`/`+0x2AFAA70`).
const COMPOUND: &str = "each flag set of a compound is one 32-bit word, and the game changes \
                        the bit given without checking it";

/// A prompt's attributes: `+0x508870` changes bit `attribute` of the 64-bit words at `+0xC0`
/// of the prompt; the prompt's next field is `+0xD0`.
const PROMPT_ATTRIBUTES: f64 = 128.0;
const ATTRIBUTE: &str = "a prompt has 128 attribute bits, and the game changes the one given \
                         without checking it";

/// A prompt's type bits: `+0x450C1A0` sets bit `type` of the word at `+0xC60`, which the game
/// resets as one word (`+0x50B1F1`); the next field is `+0xC64`.
const PROMPT_TYPE: &str = "a prompt's types are one 32-bit word, and the game sets the bit \
                           given without checking it";

/// Blocked action prompt kinds: `+0x45112E0` sets bit `promptKind` at `+0x1ADC` of the player
/// prompt state; every other use reads that field as one word (`+0x369DC11`, `+0x50727B1`).
const PROMPT_KIND: &str = "the blocked prompt kinds are one 32-bit word, and the game changes \
                           the bit given without checking it";

/// A story character's request slots: `+0x1A33F10` jumps through a table of nine code addresses
/// at `+0x78B0AB8` by slot (the second table starts nine entries on, `+0x2847E6D`), and the
/// slots are 16-byte entries the game reaches with no check (`+0x1A33B76`, `+0x19D0A9C`).
const REQUEST_SLOTS: f64 = 9.0;
const REQUEST: &str = "a story character has nine request slots, and the game calls code \
                       through the table entry of the slot given without checking it";

/// A vehicle's disabled behaviour flags: `+0x56B18C0` clears bit `flag` of the word at `+0x40`,
/// which `+0x4A67512` then tests whole for "none left".
const BEHAVIOUR: &str = "a vehicle's behaviour flags are one 32-bit word, and the game clears \
                         the bit given without checking it";

/// The script global flags: `+0x4AA0390` changes bit `flag` of the set at `+0xA922EB0`, which
/// the game clears as one 64-bit word (`+0x2ABBAD8`); the next global is at `+0xA922EB8`.
const GLOBAL_FLAG_BITS: f64 = 64.0;
const GLOBAL_FLAG: &str = "there are 64 script global flags, and the game changes the one given \
                           without checking it";

/// The easing curves: `+0x5210E10` jumps through the table at `+0x6510570` by curve, which
/// holds 42 code addresses and then data.
const EASING_CURVES: f64 = 42.0;
const EASING: &str = "there are 42 easing curves, and the game calls the code of the one given \
                      without checking it";

/// Bink movie display slots: `+0x3A1AD40` writes the 28-byte slot at `+0x9165920`; the game
/// walks the same array as eight slots (`+0x39CC300`).
const MEDIA_SLOTS: f64 = 8.0;
const MEDIA: &str = "there are eight movie display slots, and the game writes the one given \
                     without checking it";

/// Message history kinds: `+0x1B91D10` counts a message in the word at `+8 + kind*4` of the
/// history, whose record ring starts at `+0xD0`; 0 records nothing.
const MESSAGE_KINDS: f64 = 50.0;
const HISTORY: &str = "the message history counts 49 kinds, and the game adds to the count of \
                       the one given without checking it";

/// A rope's two ends: `+0xA83CA0` writes the 32-byte entry at `+0x60 + end*32`; every caller in
/// the game passes 0 or 1, and the rope's own fields go on at `+0xA0`.
const ROPE_ENDS: f64 = 2.0;
const ROPE: &str = "a rope has two ends, and the game writes the one given without checking it";

/// A pool table's balls: `+0x38FEA40` writes `+0x600 + ball*16` and `+0x700 + ball*128`, and a
/// second array of the same stride starts at `+0xF00` (`+0x38FF6D0`): sixteen balls.
const BALLS: f64 = 16.0;
const BALL: &str = "a pool table has sixteen balls, and the game writes the one given without \
                    checking it";

/// The global script sets: `+0x2B1D110` clears the 16-byte set at `set*16` of a 0x80-byte
/// manager (`+0x2B1CDA4`) whose destructor frees seven sets (`+0x2B1CE10`).
const SCRIPT_SETS: f64 = 7.0;
const SCRIPT_SET: &str = "there are seven global script sets, and the game clears the one given, \
                          calling through what it holds, without checking it";

/// A content location group's flags: `+0x2F6D210` / `+0x2F6D280` change bit `flag` of the set at
/// `+0x50` of the group's 0x70-byte entry once `+0x58` is set; the game moves `+0x50` and `+0x54`
/// together when the table grows (`+0x2F67762`, `+0x2F67776`), and `+0x58` follows.
const CONTENT_FLAG_BITS: f64 = 64.0;
const CONTENT: &str = "a content location group has 64 flag bits, and the game changes the one \
                       given without checking it";

/// An atmosphere's timecycle parameter: `+0x4343870` compares the component only with the
/// record's count (signed, `+0x43438C0`), then writes the float into the four-float vector at
/// `+0x20` of the record and into a four-float vector on its own stack (`+0x4343A23`).
const COMPONENTS: f64 = 4.0;
const COMPONENT: &str = "the parameter is a vector of four floats, and the game writes the one \
                         given into a copy on its own stack without checking it";

/// Rotation orders: the game turns a rotation into a quaternion with the sign masks of the
/// order's 32-byte entry in the table at `+0x66FDDB0`, six entries followed by code addresses
/// (`movsxd`, `shl 5` and no compare: `+0x3C36ACB`, `+0x58C46EE`, `+0x4C20979`). The game's
/// scripts pass 2, or 0.
const ROTATION_ORDERS: f64 = 6.0;
const ROTATION_ORDER: &str = "there are six rotation orders, and the game reads the one given \
                              from its table without checking it";

/// Every limit of this file: `(native, parameter, count)` through [`index`].
pub const ARRAY_LIMITS: &[Limit] = &[
    index("_ENABLE_FLOOR_OF_ELEVATOR", 1, WORD_BITS, FLOOR),
    index("_DISABLE_FLOOR_OF_ELEVATOR", 1, WORD_BITS, FLOOR),
    index("_SET_TAG_BIT_OF_LOCATION_GROUP", 1, TAG_BITS, TAG),
    index("_CLEAR_TAG_BIT_OF_LOCATION_GROUP", 1, TAG_BITS, TAG),
    index("_SET_SCRIPT_STATE_BIT_OF_COMPOUND", 1, WORD_BITS, COMPOUND),
    index(
        "_IS_SCRIPT_STATE_BIT_OF_COMPOUND_SET",
        1,
        WORD_BITS,
        COMPOUND,
    ),
    index("_SET_STATE_FLAG_OF_COMPOUND", 1, WORD_BITS, COMPOUND),
    index("_IS_STATE_FLAG_OF_COMPOUND_SET", 1, WORD_BITS, COMPOUND),
    index("_SET_MAP_LOCATION_FLAG_OF_COMPOUND", 1, WORD_BITS, COMPOUND),
    index("_SET_ATTRIBUTE_FLAG_OF_COMPOUND", 1, WORD_BITS, COMPOUND),
    index("_UI_PROMPT_SET_ATTRIBUTE", 1, PROMPT_ATTRIBUTES, ATTRIBUTE),
    index("_UI_PROMPT_SET_TYPE", 1, WORD_BITS, PROMPT_TYPE),
    index(
        "_SET_PLAYER_ACTION_PROMPT_KIND_BLOCKED",
        0,
        WORD_BITS,
        PROMPT_KIND,
    ),
    index(
        "_CLEAR_PLAYER_ACTION_PROMPT_KIND_BLOCKED",
        0,
        WORD_BITS,
        PROMPT_KIND,
    ),
    index("SET_PLAYER_CONTROL", 1, REQUEST_SLOTS, REQUEST),
    index(
        "_CLEAR_PLAYER_CHARACTER_STATE_REQUEST",
        1,
        REQUEST_SLOTS,
        REQUEST,
    ),
    index(
        "_CLEAR_PLAYER_CHARACTER_STATE_REQUEST_FOR_ALL",
        0,
        REQUEST_SLOTS,
        REQUEST,
    ),
    index(
        "_CLEAR_PLAYER_CHARACTER_STATE_REQUEST_SLOT",
        1,
        REQUEST_SLOTS,
        REQUEST,
    ),
    index("_DISABLE_VEHICLE_BEHAVIOUR_FLAG", 1, WORD_BITS, BEHAVIOUR),
    index("_SET_SCRIPT_GLOBAL_FLAG", 0, GLOBAL_FLAG_BITS, GLOBAL_FLAG),
    index("_EVALUATE_EASING_CURVE", 0, EASING_CURVES, EASING),
    index("_EVALUATE_EASING_CURVE_LERP", 0, EASING_CURVES, EASING),
    index("_EVALUATE_EASING_CURVE_MAP_RANGE", 0, EASING_CURVES, EASING),
    index("_QUEUE_BINK_MOVIE_DISPLAY_MEDIA", 0, MEDIA_SLOTS, MEDIA),
    index("_RECORD_MESSAGE_HISTORY_ENTRY", 1, MESSAGE_KINDS, HISTORY),
    index("_ROPE_SET_LENGTH", 2, ROPE_ENDS, ROPE),
    index("_SET_POOL_TABLE_BALL_OBJECT", 1, BALLS, BALL),
    index("_SET_POOL_BALL_POSITION", 1, BALLS, BALL),
    index("_CLEAR_GLOBAL_SCRIPT_SET", 0, SCRIPT_SETS, SCRIPT_SET),
    index(
        "_MARK_CONTENT_LOCATION_GROUP_FLAG",
        1,
        CONTENT_FLAG_BITS,
        CONTENT,
    ),
    index(
        "_UNMARK_CONTENT_LOCATION_GROUP_FLAG",
        1,
        CONTENT_FLAG_BITS,
        CONTENT,
    ),
    index("_SET_ATMOSPHERE_TIMECYCLE_PARAM", 1, COMPONENTS, COMPONENT),
    index(
        "ATTACH_ENTITY_TO_ENTITY",
        9,
        ROTATION_ORDERS,
        ROTATION_ORDER,
    ),
    index(
        "_ATTACH_VOLUME_TO_ENTITY",
        4,
        ROTATION_ORDERS,
        ROTATION_ORDER,
    ),
    index("CREATE_PICKUP_ROTATE", 5, ROTATION_ORDERS, ROTATION_ORDER),
];
