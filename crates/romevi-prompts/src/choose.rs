// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the framework's lookup hook answers, decided on the UI runtime's thread from a few
//! numbers: the look (keys, Xbox, PlayStation), the situation, the cap each pad control shows
//! there ([`Table`]) and what the served movie exports. No lock and no allocation: every name is
//! made once ([`names`]).

use std::sync::OnceLock;

use crate::bindings::Bindings;
use crate::icons::{ICON_CLASS, controls, icon_number};
use crate::labels::{CAPS, Cap};
use crate::live::{PROBE, live_class};
use crate::movie::{Exports, KEY, MULTI, PLAYSTATION, XBOX, class};
use crate::pad::PadControl;
use crate::rules::{self, Runtime, Situation};

/// What the prompts show now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Keys,
    Xbox,
    PlayStation,
}

/// The cap of each pad control in each situation; [`NO_CAP`] for the pad's picture.
pub type Table = [[Cap; PadControl::ALL.len()]; Situation::ALL.len()];
pub const NO_CAP: Cap = Cap::MAX;

/// The table of `b`'s caps in every situation, as `runtime` remaps the keys in a vehicle; a cap
/// the served movie does not export is passed over for the next key.
#[must_use]
pub fn table(runtime: Runtime, b: &Bindings, exports: &Exports) -> Table {
    let mut table = [[NO_CAP; PadControl::ALL.len()]; Situation::ALL.len()];
    for situation in Situation::ALL {
        for &control in PadControl::ALL {
            let has = |cap: Cap| exports.has_cap(cap);
            table[situation.index()][control.index()] =
                rules::cap(runtime, b, situation, control, &has).unwrap_or(NO_CAP);
        }
    }
    table
}

/// Every class name an answer can be, made once.
pub struct Names {
    pub xbox: Vec<Box<[u8]>>,
    pub playstation: Vec<Box<[u8]>>,
    pub multi: Vec<Box<[u8]>>,
    pub live: Vec<Box<[u8]>>,
    pub keys: Vec<Box<[u8]>>,
}

#[must_use]
pub fn names() -> &'static Names {
    static NAMES: OnceLock<Names> = OnceLock::new();
    NAMES.get_or_init(|| {
        let numbers = |prefix: &[u8]| (0..64).map(|n| class(prefix, n).into()).collect();
        Names {
            xbox: numbers(XBOX),
            playstation: numbers(PLAYSTATION),
            multi: numbers(MULTI),
            live: (0..64).map(|n| live_class(n).into()).collect(),
            keys: (0..CAPS as u32).map(|cap| class(KEY, cap).into()).collect(),
        }
    })
}

/// What one answer depends on.
pub struct Now<'a> {
    pub look: Look,
    pub situation: Situation,
    pub table: &'a dyn Fn(Situation, PadControl) -> Cap,
    pub exports: Exports,
}

fn bit(bits: u64, number: u32) -> bool {
    number < 64 && bits & (1 << number) != 0
}

/// The class icon `number` shows now; `None`: the Xbox picture.
#[must_use]
pub fn shown(now: &Now, number: u32) -> Option<&'static [u8]> {
    let names = names();
    let at = usize::try_from(number).ok()?;
    match now.look {
        Look::Xbox => None,
        Look::PlayStation => bit(now.exports.playstation, number).then(|| &*names.playstation[at]),
        Look::Keys => match controls(number)? {
            [control] => {
                let cap = (now.table)(now.situation, *control);
                (cap != NO_CAP && now.exports.has_cap(cap))
                    .then(|| names.keys.get(usize::from(cap)).map(|name| &**name))
                    .flatten()
            }
            _ => bit(now.exports.multi, number).then(|| &*names.multi[at]),
        },
    }
}

/// The names to look up in place of `name`, in order: an icon class of the title's becomes its
/// live class, when the served movie has one; a live icon's probe becomes the class to show now,
/// then the Xbox picture. Anything else: none.
#[must_use]
pub fn answer(now: &Now, name: &[u8]) -> [Option<&'static [u8]>; 2] {
    let names = names();
    if let Some(rest) = name.strip_prefix(PROBE) {
        let Some(number) = std::str::from_utf8(rest)
            .ok()
            .and_then(|digits| digits.parse::<u32>().ok())
            .filter(|&number| number < 64)
        else {
            return [None, None];
        };
        let xbox = bit(now.exports.xbox, number).then(|| &*names.xbox[number as usize]);
        return match shown(now, number) {
            Some(class) => [Some(class), xbox],
            None => [xbox, None],
        };
    }
    if name.starts_with(ICON_CLASS)
        && let Some(number) = icon_number(name)
        && bit(now.exports.live, number)
    {
        return [Some(&*names.live[number as usize]), None];
    }
    [None, None]
}

#[cfg(test)]
mod tests {
    use super::{Look, NO_CAP, Now, answer};
    use crate::labels::Cap;
    use crate::movie::Exports;
    use crate::pad::PadControl;
    use crate::rules::Situation;

    fn exports() -> Exports {
        let mut exports = Exports {
            xbox: u64::MAX,
            playstation: 1 << 30,
            multi: 1 << 17,
            live: 1 << 30 | 1 << 17,
            ..Exports::default()
        };
        exports.caps[0] = 1 << 0x20 | 1 << 0x0D;
        exports
    }

    fn table(situation: Situation, control: PadControl) -> Cap {
        match (situation, control) {
            (Situation::Menu, PadControl::A) => 0x0D,
            (_, PadControl::A) => 0x10,
            (_, PadControl::X) => 0x20,
            _ => NO_CAP,
        }
    }

    fn ask(look: Look, situation: Situation, name: &[u8]) -> [Option<String>; 2] {
        let now = Now {
            look,
            situation,
            table: &table,
            exports: exports(),
        };
        answer(&now, name).map(|n| n.map(|n| String::from_utf8_lossy(n).into_owned()))
    }

    #[test]
    fn a_probe_answers_the_class_to_show_now_then_the_xbox_picture() {
        let some = |s: &str| Some(s.to_owned());
        let xbox30 = some("romevi_xbox.Main_Button_30");
        assert_eq!(
            ask(Look::Keys, Situation::Menu, b"romevi_probe.I30"),
            [some("romevi_key.K13"), xbox30.clone()]
        );
        // Shift has no cap here: the Xbox picture.
        assert_eq!(
            ask(Look::Keys, Situation::Foot, b"romevi_probe.I30"),
            [xbox30.clone(), None]
        );
        assert_eq!(
            ask(Look::Keys, Situation::Foot, b"romevi_probe.I32"),
            [some("romevi_key.K32"), some("romevi_xbox.Main_Button_32")]
        );
        assert_eq!(
            ask(Look::Xbox, Situation::Foot, b"romevi_probe.I32"),
            [some("romevi_xbox.Main_Button_32"), None]
        );
        assert_eq!(
            ask(Look::PlayStation, Situation::Foot, b"romevi_probe.I30"),
            [some("romevi_ps.Main_Button_30"), xbox30]
        );
        assert_eq!(
            ask(Look::Keys, Situation::Foot, b"romevi_probe.I17")[0],
            some("romevi_multi.Main_Button_17")
        );
        assert_eq!(
            ask(Look::Keys, Situation::Foot, b"romevi_probe.Ix"),
            [None, None]
        );
    }

    #[test]
    fn the_table_takes_the_first_key_with_a_cap_and_menus_take_menu_keys() {
        use crate::bindings::{Bindings, DEFAULT_TEXT};
        use crate::labels::{CAPS, cap_of};
        let mut all = Exports::default();
        for cap in 0..CAPS {
            all.caps[cap / 64] |= 1 << (cap % 64);
        }
        let b = Bindings::parse(DEFAULT_TEXT);
        let table = super::table(super::Runtime::Fork, &b, &all);
        let at =
            |situation: Situation, control: PadControl| table[situation.index()][control.index()];
        assert_eq!(
            at(Situation::Menu, PadControl::A),
            cap_of(0x0D),
            "Enter in menus"
        );
        assert_ne!(at(Situation::Foot, PadControl::A), NO_CAP);
        assert_eq!(
            at(Situation::Foot, PadControl::RightStickUp),
            crate::labels::LOOK_UP
        );
        let none = super::table(super::Runtime::Fork, &b, &Exports::default());
        assert!(none.iter().flatten().all(|&cap| cap == NO_CAP));
    }

    #[test]
    fn a_title_icon_class_becomes_its_live_class_when_served() {
        let live = ask(
            Look::Keys,
            Situation::Foot,
            b"platform_xbsx.input_icons.Main_Button_30",
        );
        assert_eq!(live, [Some("romevi_live.Icon30".to_owned()), None]);
        assert_eq!(
            ask(
                Look::Keys,
                Situation::Foot,
                b"platform_xbsx.input_icons.Main_Button_31"
            ),
            [None, None]
        );
        assert_eq!(
            ask(
                Look::Keys,
                Situation::Foot,
                b"rockstar.input_icons.InputIconV2"
            ),
            [None, None]
        );
    }
}
