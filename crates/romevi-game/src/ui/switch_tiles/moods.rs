// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The small face under each tile of the character switch, hidden for characters of ours.
//!
//! It is the temperament of the story's character (`_jasonTemperament`, `_luciaTemperament`): 0 burnt
//! out, 2 furious, 3 grim, 4 calm, 5 to 7 lost for good. With 1 the page's movie does nothing, so the
//! face it had stays. No value takes it away, and no binding of the page's is about whether it is seen.
//! It means nothing for a server's characters, so the element itself is made invisible, with the UI's
//! own function for that ([`SET_VISIBLE`]).
//!
//! The elements are found from the UI's root by the names the page gives them ([`WAY`], [`SIDES`],
//! [`FACE`]). It is not put back: the way from a server to single player starts the game anew.

use super::Unusable;
use crate::image::Image;
use crate::ui::code::{self, Code};

/// `set_visible(element, visible)`: the element's own, told to its bindings and what is in it. The last
/// bytes are the name of the property it tells of.
const SET_VISIBLE: Code = Code {
    name: "the UI element's visibility",
    rva: 0xB8_44A0,
    bytes: "56 48 83 EC 20 38 91 54 01 00 00 75 06 48 83 C4 20 5E C3 88 91 54 01 00 00 BA A2 06 A8 E1",
};
/// The element everything on the screen is in, a part of the image.
const ROOT: u64 = 0x74E_40B0;

/// An element: the elements in it (how many, and where their addresses are), its name, whether it is
/// to be seen.
const CHILDREN: u64 = 0x168;
const CHILD_LIST: u64 = 0x170;
const NAME: u64 = 0x134;
const VISIBLE: u64 = 0x154;
/// More in one element than this is no element.
const MOST_CHILDREN: u32 = 256;

/// From the root to the two tiles, by name.
const WAY: [u32; 7] = [
    0x5D7D_553F,
    0x8A59_6BB3,
    // The HUD's page.
    0x521B_F930,
    0x5E5A_F3EA,
    // `STACK_BottomRightCorner`
    0xBF1F_310E,
    // `PRE_CharacterSwitch`
    0x0E63_8F82,
    // `STACK_CharactersAndIcon`
    0xBA83_44D7,
];
/// `PRE_CharacterLeft` and `PRE_CharacterRight`.
const SIDES: [u32; 2] = [0xDEE5_0B0F, 0x4454_A5D2];
/// `OBJ_Temperament`
const FACE: u32 = 0x7681_B452;

/// Hide the face under both tiles.
///
/// # Safety
/// On the game's main thread, inside the framework's script scope.
pub unsafe fn hide(image: &Image) -> Result<(), Unusable> {
    if !code::holds(image, &SET_VISIBLE) {
        return Err(Unusable::Code);
    }
    let inside = |element: u64, name: u32| {
        in_element(
            (element, name),
            |at| image.read_u32(at),
            |at| image.read_u64(at),
        )
        .ok_or(Unusable::Layout)
    };
    let tiles = WAY.into_iter().try_fold(image.at(ROOT), inside)?;
    for side in SIDES {
        let face = inside(inside(tiles, side)?, FACE)?;
        match image.read::<1>(face + VISIBLE) {
            Some([0]) => {}
            // SAFETY: the function was checked, and the element was just reached from the root by the
            // names of the page, on the thread the UI's elements are changed on.
            Some([1]) => unsafe {
                let set_visible: unsafe extern "system" fn(u64, bool) =
                    std::mem::transmute(image.at(SET_VISIBLE.rva) as usize);
                set_visible(face, false);
            },
            _ => return Err(Unusable::Layout),
        }
    }
    Ok(())
}

/// The element of this name in that element.
fn in_element(
    (element, name): (u64, u32),
    number: impl Fn(u64) -> Option<u32>,
    address: impl Fn(u64) -> Option<u64>,
) -> Option<u64> {
    let count = number(element + CHILDREN).filter(|count| *count <= MOST_CHILDREN)?;
    let list = address(element + CHILD_LIST)?;
    (0..u64::from(count))
        .filter_map(|index| address(list + index * 8))
        .filter(|child| *child != 0)
        .find(|child| number(child + NAME) == Some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_element_is_found_by_its_name_among_those_of_its_parent() {
        const PARENT: u64 = 0x1000;
        const LIST: u64 = 0x2000;
        let children = [0u64, 0x3000, 0x4000];
        let find = |name: u32, count: u32| {
            let number = |at: u64| match at {
                _ if at == PARENT + CHILDREN => Some(count),
                _ if at == children[1] + NAME => Some(SIDES[0]),
                _ if at == children[2] + NAME => Some(FACE),
                _ => None,
            };
            let address = |at: u64| match at.checked_sub(LIST) {
                _ if at == PARENT + CHILD_LIST => Some(LIST),
                Some(offset) => children.get(offset as usize / 8).copied(),
                None => None,
            };
            in_element((PARENT, name), number, address)
        };
        assert_eq!(find(FACE, 3), Some(children[2]));
        assert_eq!(find(FACE, 2), None, "past the last one");
        assert_eq!(find(WAY[0], 3), None);
        assert_eq!(find(FACE, MOST_CHILDREN + 1), None, "no element");
    }
}
