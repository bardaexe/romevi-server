// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The walk over a movie's tags.

use super::read::{Bits, Reader};
use super::{
    ACTION_SCRIPT_3, HAS_CLIP_ACTIONS, LENGTH_BITS, LONG_LENGTH, Refusal, Walk, limits, tag,
};

/// A tag's place: where its header starts, its code, and its body's bounds.
struct Tag {
    at: usize,
    code: u16,
    start: usize,
    end: usize,
}

/// Bits of a matrix's field sizes.
const FIELD_SIZE_BITS: u32 = 5;
/// `DefineSprite`'s id and frame count, before its tags.
const SPRITE_HEAD: usize = 4;
/// `DefineButton2`'s id and flags, before its action offset.
const BUTTON_2_HEAD: usize = 3;

impl Walk {
    /// Every tag from the reader's place up to `end` (or the end tag), sprites' tags inside.
    pub(super) fn tags(
        &mut self,
        reader: &mut Reader<'_>,
        end: usize,
        depth: usize,
    ) -> Result<(), Refusal> {
        while reader.at < end {
            let tag = next(reader, end)?;
            let body = &reader.bytes[tag.start..tag.end];
            if !self.began && tag.code != tag::EXPORTER_INFO {
                self.began = true;
                self.action_script_3 = tag.code == tag::FILE_ATTRIBUTES
                    && body
                        .first()
                        .is_some_and(|flags| flags & ACTION_SCRIPT_3 != 0);
            }
            if tag.code == tag::END {
                return Ok(());
            }
            refuse(&tag, body)?;
            match tag.code {
                tag::DEFINE_SPRITE => self.sprite(reader, &tag, depth)?,
                tag::IMPORT_ASSETS | tag::IMPORT_ASSETS_2 => self.import(reader, &tag)?,
                _ => {}
            }
            reader.at = tag.end;
        }
        Ok(())
    }

    fn sprite(&mut self, reader: &Reader<'_>, tag: &Tag, depth: usize) -> Result<(), Refusal> {
        if depth + 1 > limits::MAX_DEPTH {
            return Err(Refusal::TooDeep);
        }
        let mut inner = Reader {
            bytes: &reader.bytes[..tag.end],
            at: tag.start,
        };
        inner.take(SPRITE_HEAD, "a sprite")?;
        self.tags(&mut inner, tag.end, depth + 1)
    }

    fn import(&mut self, reader: &Reader<'_>, tag: &Tag) -> Result<(), Refusal> {
        let mut inner = Reader {
            bytes: &reader.bytes[..tag.end],
            at: tag.start,
        };
        let name = inner.text("an import's name")?;
        if !limits::IMPORTS
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(&name))
        {
            return Err(Refusal::Import { name, at: tag.at });
        }
        if !self.imports.contains(&name) {
            self.imports.push(name);
        }
        Ok(())
    }
}

/// The next tag's header; its body must lie before `end`.
fn next(reader: &mut Reader<'_>, end: usize) -> Result<Tag, Refusal> {
    let at = reader.at;
    let word = reader.u16("a tag's header")?;
    let code = word >> LENGTH_BITS;
    let mut length = usize::from(word & LONG_LENGTH);
    if length == usize::from(LONG_LENGTH) {
        length = reader.u32("a tag's length")? as usize;
    }
    let start = reader.at;
    let body_end = start
        .checked_add(length)
        .filter(|body_end| *body_end <= end);
    let body_end = body_end.ok_or(Refusal::Truncated { what: "a tag", at })?;
    Ok(Tag {
        at,
        code,
        start,
        end: body_end,
    })
}

/// The tag itself refused: script, or data the player may run or open.
fn refuse(tag: &Tag, body: &[u8]) -> Result<(), Refusal> {
    let script = |name| {
        Err(Refusal::Script {
            name,
            code: tag.code,
            at: tag.at,
        })
    };
    let outside = |name| {
        Err(Refusal::Outside {
            name,
            code: tag.code,
            at: tag.at,
        })
    };
    match tag.code {
        tag::DO_ACTION => script("DoAction"),
        tag::DO_INIT_ACTION => script("DoInitAction"),
        tag::DO_ABC_OLD | tag::DO_ABC => script("DoABC"),
        tag::PLACE_OBJECT_2 | tag::PLACE_OBJECT_3
            if body
                .first()
                .is_some_and(|flags| flags & HAS_CLIP_ACTIONS != 0) =>
        {
            script("clip actions in a placement")
        }
        tag::DEFINE_BUTTON if button_has_actions(tag, body)? => script("a button with actions"),
        tag::DEFINE_BUTTON_2 if button_2_has_actions(tag, body)? => script("a button with actions"),
        tag::DEFINE_BINARY_DATA => outside("DefineBinaryData"),
        tag::EXTERNAL_IMAGE | tag::EXTERNAL_IMAGE_2 => outside("an outside image"),
        tag::EXTERNAL_GRADIENT => outside("an outside gradient"),
        tag::EXTERNAL_SOUND | tag::EXTERNAL_STREAM_SOUND => outside("an outside sound"),
        _ => Ok(()),
    }
}

/// Whether a `DefineButton` has an action list: its id, its records (each a flags byte, a
/// character, a depth and a matrix; a zero byte ends them), then actions up to a zero byte.
fn button_has_actions(tag: &Tag, body: &[u8]) -> Result<bool, Refusal> {
    let mut reader = Reader { bytes: body, at: 0 };
    let located = |refusal: Refusal| match refusal {
        Refusal::Truncated { what, .. } => Refusal::Truncated { what, at: tag.at },
        other => other,
    };
    reader.u16("a button").map_err(located)?;
    while reader.u8("a button").map_err(located)? != 0 {
        reader.take(4, "a button").map_err(located)?;
        skip_matrix(&mut reader).map_err(located)?;
    }
    Ok(reader.u8("a button's actions").map_err(located)? != 0)
}

/// Whether a `DefineButton2` has conditions with actions: its action offset is not 0.
fn button_2_has_actions(tag: &Tag, body: &[u8]) -> Result<bool, Refusal> {
    let offset = body
        .get(BUTTON_2_HEAD..BUTTON_2_HEAD + 2)
        .ok_or(Refusal::Truncated {
            what: "a button",
            at: tag.at,
        })?;
    Ok(u16::from_le_bytes([offset[0], offset[1]]) != 0)
}

/// A matrix: an optional scale and rotation, then the translation, each field sized first.
fn skip_matrix(reader: &mut Reader<'_>) -> Result<(), Refusal> {
    let mut bits = Bits::new(reader, "a button's matrix");
    for _optional in 0..2 {
        if bits.take(1)? == 1 {
            let size = bits.take(FIELD_SIZE_BITS)? as u32;
            bits.take(size * 2)?;
        }
    }
    let size = bits.take(FIELD_SIZE_BITS)? as u32;
    bits.take(size * 2)?;
    Ok(())
}
