// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fields of `UiHudDataProvider._characterSwitchData` the two tiles are bound to, and what each has
//! to be for characters of ours.

/// A picture in the game's store: its dictionary's key and its texture's name.
pub type Picture = (u64, u32);

/// One character on a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub picture: Picture,
    /// Outlined in the light colour, as the story marks who is played.
    pub marked: bool,
    /// Darkened, as the story does with somebody who cannot be switched to.
    pub locked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Value {
    Number(i32),
    Name(u32),
    Key(u64),
    Flag(bool),
}

impl Value {
    pub(super) fn bytes(self) -> Vec<u8> {
        match self {
            Self::Number(value) => value.to_le_bytes().to_vec(),
            Self::Name(value) => value.to_le_bytes().to_vec(),
            Self::Key(value) => value.to_le_bytes().to_vec(),
            Self::Flag(value) => vec![u8::from(value)],
        }
    }
}

/// A field, by its offset in the part's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Field {
    pub(super) at: u64,
    pub(super) value: Value,
}

const fn field(at: u64, value: Value) -> Field {
    Field { at, value }
}

/// `_visibleSwitchCharacters`: 0 hides the right tile, 1 the left one, and 2 puts the mark of the
/// story's two characters' relationship between them. Any other shows both tiles and no such mark.
const VISIBLE_CHARACTERS: u64 = 0;
const LEFT_ONLY: i32 = 0;
const BOTH: i32 = 3;
/// `_visible`: whether the page shows the switch, with its own fade.
const VISIBLE: u64 = 140;

/// A tile's fields.
struct Side {
    mission_count: u64,
    temperament: u64,
    highlighted: u64,
    state: u64,
    cooldown_visible: u64,
    dictionary: u64,
    texture: u64,
}

/// The left tile is bound to the fields named for the story's one character, the right one to the
/// other's.
const LEFT: Side = Side {
    mission_count: 76,
    temperament: 80,
    highlighted: 84,
    state: 88,
    cooldown_visible: 120,
    dictionary: 128,
    texture: 136,
};
const RIGHT: Side = Side {
    mission_count: 12,
    temperament: 16,
    highlighted: 20,
    state: 24,
    cooldown_visible: 56,
    dictionary: 64,
    texture: 72,
};

/// A tile's states: darkened, or as it is. (2 pulses in the colour of damage.)
const DARK: i32 = 0;
const PLAIN: i32 = 1;
/// The mood under a tile. The page always shows a face there and has no value for none: with 1 it does
/// nothing, and the face stays the grim one it starts with. This is the one both of the story's
/// characters have while nothing weighs on them.
const CALM_MOOD: i32 = 3;

/// The switch down.
pub(super) const HIDDEN: [Field; 1] = [field(VISIBLE, Value::Flag(false))];

/// Everything the switch needs for `tiles`, itself last: it comes up complete.
pub(super) fn shown(tiles: &[Tile]) -> Vec<Field> {
    let visible = if tiles.len() > 1 { BOTH } else { LEFT_ONLY };
    let mut fields: Vec<Field> = [&LEFT, &RIGHT]
        .into_iter()
        .zip(tiles)
        .flat_map(|(side, tile)| side.with(tile))
        .collect();
    fields.push(field(VISIBLE_CHARACTERS, Value::Number(visible)));
    fields.push(field(VISIBLE, Value::Flag(!tiles.is_empty())));
    fields
}

impl Side {
    fn with(&self, tile: &Tile) -> [Field; 7] {
        let state = if tile.locked { DARK } else { PLAIN };
        [
            field(self.mission_count, Value::Number(0)),
            field(self.temperament, Value::Number(CALM_MOOD)),
            field(self.cooldown_visible, Value::Flag(false)),
            field(self.dictionary, Value::Key(tile.picture.0)),
            field(self.texture, Value::Name(tile.picture.1)),
            field(self.state, Value::Number(state)),
            field(self.highlighted, Value::Flag(tile.marked)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TILE: Tile = Tile {
        picture: (0x1122_3344_5566_7788, 0x99AA_BBCC),
        marked: true,
        locked: false,
    };

    fn value(fields: &[Field], at: u64) -> Option<Value> {
        let found: Vec<_> = fields.iter().filter(|field| field.at == at).collect();
        assert!(found.len() <= 1, "one value for the field at {at}");
        found.first().map(|field| field.value)
    }

    #[test]
    fn two_characters_have_a_tile_each_and_no_mark_between_them() {
        let locked = Tile {
            marked: false,
            locked: true,
            ..TILE
        };
        let fields = shown(&[TILE, locked]);
        assert_eq!(value(&fields, 0), Some(Value::Number(3)));
        assert_eq!(
            value(&fields, LEFT.dictionary),
            Some(Value::Key(TILE.picture.0))
        );
        assert_eq!(value(&fields, LEFT.highlighted), Some(Value::Flag(true)));
        assert_eq!(value(&fields, LEFT.state), Some(Value::Number(PLAIN)));
        assert_eq!(value(&fields, RIGHT.highlighted), Some(Value::Flag(false)));
        assert_eq!(value(&fields, RIGHT.state), Some(Value::Number(DARK)));
        assert_eq!(fields.last(), Some(&field(VISIBLE, Value::Flag(true))));
    }

    #[test]
    fn one_character_is_on_the_left_tile_alone() {
        let fields = shown(&[TILE]);
        assert_eq!(
            value(&fields, VISIBLE_CHARACTERS),
            Some(Value::Number(LEFT_ONLY))
        );
        assert_eq!(value(&fields, RIGHT.dictionary), None);
        assert_eq!(value(&shown(&[]), VISIBLE), Some(Value::Flag(false)));
    }

    #[test]
    fn every_field_lies_in_the_part_aligned_and_over_no_other() {
        let mut fields = shown(&[TILE, TILE]);
        fields.sort_by_key(|field| field.at);
        for field in &fields {
            assert_eq!(field.at % field.value.bytes().len() as u64, 0);
        }
        for pair in fields.windows(2) {
            assert!(pair[0].at + pair[0].value.bytes().len() as u64 <= pair[1].at);
        }
    }
}
