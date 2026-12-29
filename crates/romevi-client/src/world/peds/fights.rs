// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource wants of shared peds in a fight (the order `pedFights`): how each fights hand to
//! hand, on every copy, and a fall, of a ped this game simulates. Said by a server that announced it,
//! once this game told it what it can (`ped.support`).

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use romevi_game::pose::limp;
use romevi_session::Order;
use romevi_session::entity::{FIGHTS_ANNOUNCED, PedSupport, ped_flag};
use romevi_session::packet::ToServer;
use serde_json::{Value, json};

use super::copies::Copy;
use super::knock_down::{Able, Body, Step, step};
use super::tick::Shown;
use crate::game::{Game, native};

/// A fall that could not begin this long after it was asked for (its ped is not made yet, or an
/// event's script moves it) is dropped.
const FALL_WAITS: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Fights {
    /// Each ped's fight style by its entity id; one with its own is not in it.
    styles: BTreeMap<u32, u32>,
    /// The falls asked for and not begun: for how long, and when they came.
    falls: BTreeMap<u32, (u16, Instant)>,
    /// Whether this build can make a ped fall; none until the game was asked.
    can: Option<bool>,
    /// The server was told, this session.
    told: bool,
}

static FIGHTS: Mutex<Fights> = Mutex::new(Fights {
    styles: BTreeMap::new(),
    falls: BTreeMap::new(),
    can: None,
    told: false,
});

fn fights() -> MutexGuard<'static, Fights> {
    FIGHTS.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Fights {
    fn read(&mut self, received: &[Order], now: Instant) {
        for order in received {
            let Order::PedFights(told) = order else {
                continue;
            };
            for (ped, style) in &told.styles {
                if *style == 0 {
                    self.styles.remove(ped);
                } else {
                    self.styles.insert(*ped, *style);
                }
            }
            for (ped, ms) in &told.falls {
                self.falls.insert(*ped, (*ms, now));
            }
        }
    }

    /// The fall asked of `ped` lately, once.
    fn asked(&mut self, ped: u32, now: Instant) -> Option<u16> {
        let (ms, came) = self.falls.remove(&ped)?;
        (now.saturating_duration_since(came) < FALL_WAITS).then_some(ms)
    }

    /// What a server that has `announced` it is told, once a session.
    fn support(&mut self, announced: bool) -> Option<ToServer> {
        let knock_down = self.can.filter(|_| announced && !self.told)?;
        self.told = true;
        Some(ToServer::PedSupport(PedSupport { knock_down }))
    }
}

/// From the session thread: the server's orders of one synchronisation.
pub(super) fn orders(received: &[Order]) {
    fights().read(received, Instant::now());
}

/// For the session thread: what this game can do, once a session.
pub(super) fn support() -> Option<ToServer> {
    let announced = crate::platform::features::current()
        .is_some_and(|features| features.system(FIGHTS_ANNOUNCED));
    fights().support(announced)
}

/// The session ended: the next server tells its own, and is told anew.
pub(super) fn clear() {
    let mut fights = fights();
    let can = fights.can;
    *fights = Fights {
        can,
        ..Fights::default()
    };
}

/// Whether this build can make a ped fall: the game's message that lets one go limp for a time is
/// where it is on the build it was read from (`limp::known`). On any other nothing is called.
pub(super) fn can(game: &Game) {
    fights()
        .can
        .get_or_insert_with(|| limp::known(game.image()));
}

/// The fall of a ped this game simulates: whether it is down or getting up. Once it is up its task
/// starts again.
pub(super) fn fall(game: &Game, copy: &mut Copy, this: &Shown) -> bool {
    if !this.simulating {
        return false;
    }
    let now = Instant::now();
    let asked = fights().asked(this.shared.id.get(), now);
    let able = Able {
        dead: this.dead,
        seated: copy.seated.is_some(),
    };
    let mut body = Live {
        game,
        ped: &this.ped,
        guid: this.guid,
        frozen: this.detail.flags & ped_flag::FROZEN != 0,
    };
    if step(&mut copy.knocked, asked, able, &mut body, now) == Step::Rose {
        copy.task = None;
        copy.tasked = None;
    }
    copy.knocked.active()
}

/// The server's fight style on a copy: given once to each ped of this game, and taken back.
pub(super) fn style(game: &Game, copy: &mut Copy, this: &Shown) {
    let id = this.shared.id.get();
    let wanted = fights().styles.get(&id).copied().unwrap_or(0);
    let given = copy
        .fight_style
        .filter(|(guid, _)| *guid == this.guid)
        .map_or(0, |(_, style)| style);
    if given == wanted {
        return;
    }
    if wanted == 0 {
        game.run(
            native!("_RESET_PED_BRAWLING_STYLE"),
            std::slice::from_ref(&this.ped),
        );
    } else {
        game.run(
            native!("_SET_PED_BRAWLING_STYLE"),
            &[this.ped.clone(), json!(wanted)],
        );
    }
    copy.fight_style = Some((this.guid, wanted));
}

/// A ped this game simulates, for its fall.
struct Live<'a, 'image> {
    game: &'a Game<'image>,
    ped: &'a Value,
    guid: u128,
    /// The server holds it in place.
    frozen: bool,
}

impl Live<'_, '_> {
    fn freeze(&self, on: bool) {
        if self.frozen {
            self.game.run(
                native!("FREEZE_ENTITY_POSITION"),
                &[self.ped.clone(), json!(on)],
            );
        }
    }
}

impl Body for Live<'_, '_> {
    fn release(&mut self) {
        self.game.run(
            native!("SET_PED_CAN_RAGDOLL"),
            &[self.ped.clone(), json!(true)],
        );
        self.freeze(false);
    }

    /// Through the game's relax message, `ms` as both its shortest and its longest time. False, with
    /// nothing called, on a build that is not the checked one or for a ped the game no longer has.
    fn go_limp(&mut self, ms: u16) -> bool {
        let image = self.game.image();
        // SAFETY: the frame tick, inside the framework's script scope (`Game::new`'s promise).
        let Some(address) = (unsafe { romevi_game::hooks::entity_address(image, self.guid) })
        else {
            return false;
        };
        let ms = i32::from(ms);
        // SAFETY: as above; the ped was found this frame.
        unsafe { limp::relax(image, address, ms, ms) }
    }

    fn limp(&self) -> bool {
        crate::game::motion::limp(self.game, self.ped)
    }

    fn getting_up(&self) -> bool {
        self.game
            .bool(native!("IS_PED_GETTING_UP"), std::slice::from_ref(self.ped))
    }

    /// A ped this game simulates may fall by itself: only its place is held again.
    fn hold(&mut self) {
        self.freeze(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::order::PedFights;

    #[test]
    fn styles_are_kept_and_a_fall_is_taken_once_while_it_is_fresh() {
        let now = Instant::now();
        let mut fights = Fights::default();
        let told = |styles, falls| Order::PedFights(PedFights { styles, falls });
        fights.read(
            &[told(vec![(7, 9), (8, 3)], vec![(7, 1500), (8, 900)])],
            now,
        );
        assert_eq!(fights.styles, BTreeMap::from([(7, 9), (8, 3)]));
        assert_eq!(fights.asked(7, now), Some(1500));
        assert_eq!(fights.asked(7, now), None);
        assert_eq!(fights.asked(8, now + FALL_WAITS), None, "too late");
        fights.read(&[told(vec![(7, 0)], vec![])], now);
        assert_eq!(fights.styles, BTreeMap::from([(8, 3)]));
    }

    #[test]
    fn only_a_server_that_announced_it_is_told_and_once() {
        let mut fights = Fights::default();
        assert_eq!(fights.support(true), None, "the game was not asked yet");
        fights.can = Some(true);
        assert_eq!(fights.support(false), None, "an older server");
        let able = ToServer::PedSupport(PedSupport { knock_down: true });
        assert_eq!(fights.support(true), Some(able));
        assert_eq!(fights.support(true), None);
    }
}
