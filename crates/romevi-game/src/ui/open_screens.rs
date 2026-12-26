// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from VODKA (by skuza, a fork of larp), `crates/larp-hle/src/mouselook.rs`
// (`menu_or_paused`, `radial_wheel_active`), which has it from Darner (tyr0nsur/Darner). Changed by
// the ROME VI contributors, 2026: read through the framework's own table of the game's screens,
// behind a trait, and only when every address can be read.

//! Which of the game's own screens is open, read from the title: its front end, a pause, the pause
//! or a shop's menu, one of the pause menu's pages, or the weapon and radio wheel. The map is one of
//! those pages and counts as a menu; on a server the game does not pause behind it, so the pause
//! alone does not tell it.

use super::pause::apps::{self, PAGES, PAUSE_MENU, PHASE_SHOWN};
use super::pause::code::SCREEN_MANAGER;
use super::pause::memory::Memory;
use crate::image::Image;

/// One byte each, not 0 while it holds: the front end is up; the player, a menu or the system
/// paused the game.
const PAUSES: [u64; 4] = [0x984_8C01, 0xABB_E2E0, 0xABB_E2E1, 0x744_6278];
/// The local player's object; none before the world is there.
const LOCAL_PLAYER: u64 = 0xAB5_6E38;
/// The screens' names, hashed: a shop's menu, and the weapon and radio wheel.
const SHOP_MENU: u32 = 0x4CE0_2008;
const WHEEL: u32 = 0x2C79_0E9C;
/// Of a screen: its flags, and what is still under way (16 bits, 0 when it stands).
const FLAGS: u64 = 0x34;
const UNDER_WAY: u64 = 0x38;
/// The flags: hidden, unless kept visible.
const HIDDEN: u32 = 1;
const KEPT_VISIBLE: u32 = 2;

/// What is open of the game's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Open {
    /// A menu, a pause, or no world yet.
    pub menu: bool,
    /// The weapon and radio wheel, in the world.
    pub wheel: bool,
}

/// The screen's app when it is on screen and not hidden, and what is still under way on it.
fn up(memory: &impl Memory, manager: u64, screen: u32) -> Option<u16> {
    let app = apps::find(memory, manager, screen)?;
    let flags = memory.u32(app.at + FLAGS)?;
    let under_way = memory.u16(app.at + UNDER_WAY)?;
    let seen = flags & KEPT_VISIBLE != 0 || flags & HIDDEN == 0;
    (app.phase == PHASE_SHOWN && seen).then_some(under_way)
}

/// Whether the screen is up and stands.
fn shown(memory: &impl Memory, manager: u64, screen: u32) -> bool {
    up(memory, manager, screen) == Some(0)
}

/// Whether the pause menu or one of its pages is up, also while something on it is still under way:
/// the menu has a page lying over it or just closing, the map loads as it is moved.
fn page_up(memory: &impl Memory, manager: u64, page: u32) -> bool {
    up(memory, manager, page).is_some()
}

fn read(memory: &impl Memory, base: u64) -> Open {
    let paused = PAUSES
        .iter()
        .any(|&at| memory.u8(base + at).is_some_and(|byte| byte != 0));
    let world = memory.pointer(base + LOCAL_PLAYER).is_some();
    let manager = memory.pointer(base + SCREEN_MANAGER);
    let on_screen = |screen| manager.is_some_and(|manager| shown(memory, manager, screen));
    let page = || {
        let up = |page| manager.is_some_and(|manager| page_up(memory, manager, page));
        up(PAUSE_MENU) || PAGES.into_iter().any(up)
    };
    let menu = paused || !world || on_screen(SHOP_MENU) || page();
    Open {
        menu,
        wheel: !menu && on_screen(WHEEL),
    }
}

/// What is open now.
pub fn now(image: &Image) -> Open {
    read(image, image.at(0))
}

#[cfg(test)]
mod tests {
    use super::super::pause::memory::Made;
    use super::*;

    const BASE: u64 = 0x1_4000_0000;
    const MANAGER: u64 = 0x10_0000;
    const ROWS: u64 = 0x20_0000;
    const APPS: u64 = 0x30_0000;
    const PHASE_AT: u64 = 0x3A;
    const IDLE: u8 = apps::PHASE_IDLE;

    /// The title in play, with these screens and their phases, sorted by hash as the game has them.
    fn title<const SCREENS: usize>(screens: [(u32, u8); SCREENS]) -> Made {
        let mut memory = Made::default();
        for at in PAUSES {
            memory.put(BASE + at, &[0]);
        }
        memory.put_u64(BASE + LOCAL_PLAYER, 0x40_0000);
        memory.put_u64(BASE + SCREEN_MANAGER, MANAGER);
        memory.put_u64(MANAGER + 0x20, ROWS);
        memory.put_u16(MANAGER + 0x28, screens.len() as u16);
        for (index, (hash, phase)) in (0u64..).zip(screens) {
            let app = APPS + index * 0x100;
            memory.put_u32(ROWS + index * 16, hash);
            memory.put_u64(ROWS + index * 16 + 8, app);
            memory.put_u32(app + FLAGS, 0);
            memory.put_u16(app + UNDER_WAY, 0);
            memory.put(app + PHASE_AT, &[phase]);
        }
        memory
    }

    fn in_play() -> Made {
        title([(PAUSE_MENU, IDLE), (WHEEL, IDLE), (SHOP_MENU, IDLE)])
    }

    const NOTHING: Open = Open {
        menu: false,
        wheel: false,
    };
    const MENU: Open = Open {
        menu: true,
        wheel: false,
    };

    #[test]
    fn in_play_nothing_is_open() {
        assert_eq!(read(&in_play(), BASE), NOTHING);
    }

    #[test]
    fn each_pause_and_a_missing_world_are_a_menu() {
        for at in PAUSES {
            let mut memory = in_play();
            memory.put(BASE + at, &[1]);
            assert_eq!(read(&memory, BASE), MENU, "{at:#x}");
        }
        let mut memory = in_play();
        memory.put_u64(BASE + LOCAL_PLAYER, 0);
        assert_eq!(read(&memory, BASE), MENU);
    }

    #[test]
    fn a_menu_on_screen_hides_the_wheel() {
        let shown = PHASE_SHOWN;
        let wheel = title([(PAUSE_MENU, IDLE), (WHEEL, shown), (SHOP_MENU, IDLE)]);
        let open = Open {
            menu: false,
            wheel: true,
        };
        assert_eq!(read(&wheel, BASE), open);
        let shop = title([(PAUSE_MENU, IDLE), (WHEEL, shown), (SHOP_MENU, shown)]);
        assert_eq!(read(&shop, BASE), MENU);
        let pause = title([(PAUSE_MENU, shown), (WHEEL, IDLE), (SHOP_MENU, IDLE)]);
        assert_eq!(read(&pause, BASE), MENU);
    }

    #[test]
    fn the_pause_menu_and_each_of_its_pages_are_a_menu_while_nothing_pauses() {
        for page in PAGES.into_iter().chain([PAUSE_MENU]) {
            let up = title([(page, PHASE_SHOWN)]);
            assert_eq!(read(&up, BASE), MENU, "{page:#x}");
            let gone = title([(page, IDLE)]);
            assert_eq!(read(&gone, BASE), NOTHING, "{page:#x}");
            let mut loading = title([(page, PHASE_SHOWN)]);
            loading.put_u16(APPS + UNDER_WAY, 1);
            assert_eq!(read(&loading, BASE), MENU, "{page:#x} while it loads");
        }
    }

    #[test]
    fn a_screen_that_is_hidden_or_still_moving_is_not_open() {
        for screen in [PAUSE_MENU, SHOP_MENU] {
            let mut memory = title([(screen, PHASE_SHOWN)]);
            memory.put_u32(APPS + FLAGS, HIDDEN);
            assert_eq!(read(&memory, BASE), NOTHING, "{screen:#x}");
        }
        let mut memory = title([(SHOP_MENU, PHASE_SHOWN)]);
        memory.put_u32(APPS + FLAGS, HIDDEN | KEPT_VISIBLE);
        assert_eq!(read(&memory, BASE), MENU);
        memory.put_u16(APPS + UNDER_WAY, 1);
        assert_eq!(read(&memory, BASE), NOTHING);
    }
}
