// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What comes off a ped before a look goes on: SixM's `mods/sixm/src/outfit_strip.rs`
//! (GPL-3.0-or-later, commit `8bb87d7b`), adapted for ROME VI in December 2026 (the game call is
//! in `super::strip`, through this crate's guarded reads).
//!
//! A street character's clothes are part of its model's look, not items the
//! game's take-off command knows, so they come off the way the game's own
//! wardrobe takes a whole category off: its MetaPed removal of a list of
//! categories. Only clothing and accessories are named; the body, face, hair
//! and skin never are. A ped whose clothes are its skin (no body layers under
//! them) is left alone: taking its clothes off would leave holes.
//!
//! The removal routine, its first bytes and flags, a game runtime's detour over its
//! entry, where a piece's category is kept and which categories are clothes
//! and which are the body follow Kerosene's MetaPed research (`src/metaped.cpp`,
//! github.com/ACDevkit/Kerosene), by ACDevkit and the Kerosene contributors,
//! under the MIT licence (its notice is in the root `NOTICE.md`).

/// Removes every component in a list of categories: (CPed*, {u32* categories,
/// u32 count, u32 0}*, removed out or null, u8 flags). Address, first bytes
/// and flags from Kerosene's MetaPed research (MIT, github.com/ACDevkit/Kerosene).
pub(super) const REMOVE: u64 = 0x027A_B720;
/// The removal routine's first bytes as this build has them.
pub(super) const REMOVE_STARTS: [u8; REMOVE_CHECKED] = [
    0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x85, 0xc9, 0x74, 0x48, 0x83,
    0x7a, 0x08, 0x00, 0x48, 0x89, 0xd7, 0x74, 0x3f, 0x8b, 0xa9, 0x9c, 0x00, 0x00, 0x00,
];
/// How many of its first bytes are checked.
pub(super) const REMOVE_CHECKED: usize = 30;
/// The first byte of a `jmp rel32` and a `nop`, as a detour writes them.
const JUMP: u8 = 0xe9;
const NOP: u8 = 0x90;
/// The length of a `jmp rel32`.
const JUMP_BYTES: usize = 5;

/// A runtime may detour the routine's entry: a jump and five NOPs over its first
/// 10 bytes. The game's own callers go through it too, so it's called the same.
const DETOURED: usize = 10;
/// The flags the game's own wardrobe passes for a removal.
pub(super) const FLAGS: u64 = 0x1d;

/// The hash the game names a category by.
const fn joaat(name: &str) -> u32 {
    let b = name.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < b.len() {
        h = h.wrapping_add(b[i].to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// The categories of clothes and accessories that come off. Each is also
/// taken off in its `alt` and `proxy` versions (see [`categories`]).
const CLOTHES: [&str; 47] = [
    // over the body
    "shirts",
    "tshirts",
    "tanktops",
    "sweatshirts",
    "hoodies",
    "jackets",
    "coats",
    "vests",
    "gilets",
    "dress",
    "pants",
    "shorts",
    "skirts",
    "shoes",
    "boots",
    "socks",
    "gloves",
    "armortorso",
    "armorarm",
    "armorleg",
    // on and over the clothes
    "hats",
    "helmets",
    "masks",
    "shades",
    "goggles",
    "headphones",
    "haircaps",
    "hairaccessories",
    "bandanas",
    "neckwear",
    "necklaces",
    "rings",
    "watches",
    "piercings",
    "badges",
    "pins",
    "patches",
    "beltbuckles",
    "suspenders",
    "aprons",
    "holstersshoulder",
    "holstersleg",
    "holstersarm",
    "backpacks",
    "handbags",
    "dufflebags",
    "slings",
];
/// Taken off as they are, with no `alt` or `proxy` versions.
const PLAIN: [&str; 3] = ["costume", "cycling", "bracelets"];

/// The two layers of body under the clothes, in either of the two ways models
/// have them.
const BODY: [[u32; 2]; 2] = [
    [joaat("basetops"), joaat("basebottoms")],
    [joaat("bodyuppers"), joaat("bodylowers")],
];

/// Every category hash that comes off.
fn categories() -> Vec<u32> {
    let mut out = Vec::with_capacity(CLOTHES.len() * 3 + PLAIN.len());
    for name in CLOTHES {
        out.push(joaat(name));
        out.push(joaat(&format!("alt{name}")));
        out.push(joaat(&format!("proxy{name}")));
    }
    out.extend(PLAIN.map(joaat));
    out
}

/// Whether pieces in `category` come off when a ped is stripped (clothes and accessories; never
/// the body, face, hair or skin).
pub fn comes_off(category: u32) -> bool {
    categories().contains(&category)
}

/// What a strip did: categories taken off, and clothing categories left on
/// because they held a piece that couldn't be put back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stripped {
    pub off: usize,
    pub kept: usize,
}

/// What to take off a ped drawn with `worn` pieces (item, category): the
/// clothing categories in it, or why nothing may come off. With `may_go`, a
/// category comes off only when every piece drawn in it is one of those
/// items (what can be put back, or was put on by a script); the others stay,
/// counted as kept.
pub fn plan(
    worn: &[(u32, u32)],
    may_go: Option<&[u32]>,
) -> Result<(Vec<u32>, usize), &'static str> {
    let has = |c: u32| worn.iter().any(|&(_, cat)| cat == c);
    if !BODY.iter().any(|[up, down]| has(*up) && has(*down)) {
        return Err("this model has no body under its clothes");
    }
    let goes = |c: u32| {
        may_go.is_none_or(|ok| {
            worn.iter()
                .filter(|&&(_, cat)| cat == c)
                .all(|(item, _)| *item != 0 && ok.contains(item))
        })
    };
    let mut clothes: Vec<u32> = categories().into_iter().filter(|c| has(*c)).collect();
    clothes.sort_unstable();
    clothes.dedup();
    let (off, kept): (Vec<u32>, Vec<u32>) = clothes.into_iter().partition(|&c| goes(c));
    Ok((off, kept.len()))
}

/// The routine's first bytes as the build has them, or with a runtime's detour
/// over its entry and the rest unchanged.
pub(super) fn starts_right(got: &[u8; REMOVE_CHECKED]) -> bool {
    got == &REMOVE_STARTS
        || (got[0] == JUMP
            && got[JUMP_BYTES..DETOURED].iter().all(|&byte| byte == NOP)
            && got[DETOURED..] == REMOVE_STARTS[DETOURED..])
}

/// The list of categories the removal routine takes.
#[repr(C)]
pub(super) struct Slice {
    pub(super) categories: *const u32,
    pub(super) count: u32,
    pub(super) reserved: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_names_hash_as_the_game_names_them() {
        assert_eq!(joaat("shirts"), 0x1b3e_549c);
        assert_eq!(joaat("altshirts"), 0xd0c4_e8d3);
        assert_eq!(joaat("proxyshoes"), 0xf861_e7ca);
        assert_eq!(joaat("basetops"), 0x3459_6ce1);
        assert_eq!(joaat("bodyuppers"), 0x3817_131d);
    }

    #[test]
    fn only_clothes_come_off_and_only_over_a_body() {
        let (shirts, hats, heads, hair) = (
            joaat("shirts"),
            joaat("hats"),
            joaat("heads"),
            joaat("hair"),
        );
        let body = [joaat("basetops"), joaat("basebottoms")];
        let worn: Vec<(u32, u32)> = [
            body[0],
            body[1],
            shirts,
            hats,
            heads,
            hair,
            joaat("altpants"),
        ]
        .iter()
        .enumerate()
        .map(|(i, &c)| (i as u32 + 1, c))
        .collect();
        let mut want = vec![shirts, hats, joaat("altpants")];
        want.sort_unstable();
        assert_eq!(plan(&worn, None), Ok((want, 0)));
        // The story models' body layers count too.
        assert!(
            plan(
                &[
                    (1, joaat("bodyuppers")),
                    (2, joaat("bodylowers")),
                    (3, shirts)
                ],
                None
            )
            .is_ok()
        );
        // Clothes that are the skin stay on.
        assert!(plan(&[(1, shirts), (2, hats)], None).is_err());
        assert!(plan(&[(1, body[0]), (2, shirts)], None).is_err());
    }

    #[test]
    fn a_category_with_a_piece_that_cant_go_back_stays_on() {
        let (shirts, hats, pants) = (joaat("shirts"), joaat("hats"), joaat("pants"));
        let worn = [
            (1, joaat("basetops")),
            (2, joaat("basebottoms")),
            (10, shirts),
            (11, hats),
            (12, hats),
            (13, pants),
            (0, pants),
        ];
        // 12 (a second hat) wasn't read, and a pants piece has no item.
        let (off, kept) = plan(&worn, Some(&[10, 11, 13])).unwrap();
        assert_eq!((off, kept), (vec![shirts], 2));
        // With nothing to keep, everything that is clothing comes off.
        let (off, kept) = plan(&worn, None).unwrap();
        assert_eq!((off.len(), kept), (3, 0));
    }

    #[test]
    fn the_routine_is_called_as_built_or_behind_a_runtimes_detour() {
        assert!(starts_right(&REMOVE_STARTS));
        let mut detoured = REMOVE_STARTS;
        detoured[..DETOURED].copy_from_slice(&[0xe9, 1, 2, 3, 4, 0x90, 0x90, 0x90, 0x90, 0x90]);
        assert!(starts_right(&detoured));
        // Anything else moved is another build: left alone.
        let mut other = detoured;
        other[20] ^= 1;
        assert!(!starts_right(&other));
        let mut short = detoured;
        short[7] = 0xcc;
        assert!(!starts_right(&short));
    }

    #[test]
    fn the_body_and_the_person_are_never_named() {
        let never = [
            "basetops",
            "basebottoms",
            "bodyuppers",
            "bodylowers",
            "heads",
            "eyes",
            "teeth",
            "hair",
            "beard",
            "fingernails",
            "skintone",
            "fullbody",
            "eyelashes",
            "hairstrands",
        ];
        let off = categories();
        for name in never {
            assert!(!off.contains(&joaat(name)), "{name}");
            assert!(!comes_off(joaat(name)), "{name}");
        }
        assert!(comes_off(joaat("tshirts")) && comes_off(joaat("altshirts")));
    }
}
