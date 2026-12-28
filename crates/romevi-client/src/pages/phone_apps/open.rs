// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The app that is open: its page's calls, the phone's buttons for it, and what ends it.

use std::time::{Duration, Instant};

use romevi_nui::ipc::{PHONE_VIEW, Press};
use romevi_session::packet::ToServer;
use romevi_session::phone::apps::{Content, Done};
use serde_json::{Value, json};

use super::back::{Back, Do};
use super::list::List;
use crate::game::{Game, native};
use crate::pages::{dui, host};
use crate::platform::{phone_apps as shared, phone_screen as screen};

/// The control group the player's own actions are read in.
const PLAYER_CONTROLS: u32 = 0;
/// `INPUT_GAME_MENU_UP`, `_DOWN`, `_LEFT`, `_RIGHT` and `_ACCEPT`: the game's menus' own buttons, on
/// the keyboard and on a pad.
const BUTTONS: [(u32, Press); 5] = [
    (0x911C_B09E, Press::Up),
    (0x4403_F97F, Press::Down),
    (0xAD7F_CC5B, Press::Left),
    (0x65F9_EC5B, Press::Right),
    (0x43DB_F61F, Press::Accept),
];
/// `INPUT_GAME_MENU_CANCEL`.
const BACK: u32 = 0x3085_88E6;
/// How long after an app opened its page hears no button: the press that opened it is over.
const SETTLE: Duration = Duration::from_millis(250);
/// How long an app's page may take to its first picture (the pages' host may have to start), and
/// from there to the phone's screen.
const FIRST_PICTURE: Duration = Duration::from_secs(10);
const ON_SCREEN: Duration = Duration::from_secs(2);
/// The app that is open.
pub(super) struct Open {
    pub(super) app: u32,
    pub(super) content: Content,
    pub(super) since: Instant,
    /// Since when its picture is there and the phone's screen does not show it.
    pub(super) unseen: Option<Instant>,
    /// The phone's screen showed its page.
    pub(super) drawn: bool,
    /// The keyboard and the mouse, as the server or the page asked for them.
    pub(super) hands: (bool, bool),
    /// A text field of the page has the focus.
    pub(super) typing: bool,
    pub(super) back: Back,
    pub(super) list: List,
}

impl Open {
    /// What the page called. Whether the app closes for it.
    pub(super) fn called(&mut self, name: &str, body: Value) -> bool {
        let said = |field: &str| body.get(field).and_then(Value::as_bool).unwrap_or(false);
        match name {
            "home" => return true,
            "stay" => self.back.stays(),
            "typing" => {
                self.typing = said("on");
                self.give_hands();
            }
            "focus" => {
                self.hands = (said("focus"), said("focus") && said("cursor"));
                self.give_hands();
            }
            "ready" => self.list.begin(),
            "act" => match serde_json::from_value::<Done>(body) {
                Ok(done) if done.app == self.app => shared::say(ToServer::PhoneAct(done)),
                Ok(_) => {}
                Err(error) => tracing::warn!("phone: the list page said nothing known: {error}"),
            },
            _ => {}
        }
        false
    }

    /// The keyboard and the mouse, as they are asked for now.
    pub(super) fn give_hands(&self) {
        let (keyboard, cursor) = self.hands;
        host::view_focus(PHONE_VIEW, keyboard || self.typing, cursor);
    }

    /// The phone's buttons, for the page. Whether the app closes for back.
    pub(super) fn buttons(&mut self, game: &Game, now: Instant) -> bool {
        let asked =
            |native, action: u32| game.bool(native, &[json!(PLAYER_CONTROLS), json!(action)]);
        let settled = now.saturating_duration_since(self.since) >= SETTLE;
        if settled && screen::page() {
            for (action, press) in BUTTONS {
                if asked(native!("IS_CONTROL_JUST_PRESSED"), action) {
                    host::press(press);
                }
            }
        }
        let pressed = shared::take_backs() > 0;
        let down = asked(native!("IS_CONTROL_PRESSED"), BACK) || shared::escape_held();
        match self.back.step(pressed, down, now) {
            Some(Do::Home) => return true,
            // A page that shows nothing yet has nothing to say to it.
            Some(Do::Ask) if !screen::page() => return true,
            Some(Do::Ask) => host::press(Press::Back),
            None => {}
        }
        false
    }

    /// Why the player cannot see or use its page, once that is so.
    pub(super) fn lost(&mut self, now: Instant) -> Option<&'static str> {
        if !dui::app_answers() {
            return Some("its page stopped answering or could not be made");
        }
        if !screen::page() {
            let late = now.saturating_duration_since(self.since) >= FIRST_PICTURE;
            return late.then_some("its page drew nothing");
        }
        if screen::seen() {
            self.unseen = None;
            if !std::mem::replace(&mut self.drawn, true) {
                tracing::info!(
                    "phone: app {} is on the phone's screen after {} ms",
                    self.app,
                    now.saturating_duration_since(self.since).as_millis()
                );
            }
            return None;
        }
        let unseen = *self.unseen.get_or_insert(now);
        (now.saturating_duration_since(unseen) >= ON_SCREEN)
            .then_some("the phone's screen could not be followed; it shows from the next time the phone is taken out")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_asks_for_the_hands_and_goes_home_by_itself() {
        let mut open = Open {
            app: 7,
            content: Content::List,
            since: Instant::now(),
            unseen: None,
            drawn: false,
            hands: (false, false),
            typing: false,
            back: Back::default(),
            list: List::default(),
        };
        assert!(!open.called("focus", json!({ "focus": true, "cursor": true })));
        assert_eq!(open.hands, (true, true));
        // The mouse alone is nothing: it comes with the keyboard.
        assert!(!open.called("focus", json!({ "focus": false, "cursor": true })));
        assert_eq!(open.hands, (false, false));
        assert!(!open.called("typing", json!({ "on": true })));
        assert!(open.typing);
        assert!(!open.called("unknown", Value::Null));
        assert!(open.called("home", Value::Null));
    }
}
