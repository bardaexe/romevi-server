// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The log's lines about a press on its way: that a page of a resource is on screen, that the
//! accept button was heard there and how, which row it was on, and what the server was told. A
//! press that does nothing then says itself where it ended. A few lines a session, no more.

use romevi_game::ui::pause::pages::Event;
use romevi_session::packet::ToServer;

use super::presses::Way;

/// The most lines a session.
const MOST_LINES: u32 = 60;

pub(super) struct Trail {
    left: u32,
}

impl Default for Trail {
    fn default() -> Self {
        Self { left: MOST_LINES }
    }
}

impl Trail {
    /// Something the player did in one of our tabs, and how it was heard.
    pub fn event(&mut self, event: &Event, way: Way) {
        self.say(heard(event, way));
    }

    /// Accept was asked for as a control, but the player is on no button.
    pub fn no_button(&mut self) {
        self.say("accept was heard as a control, on no button of the page".into());
    }

    /// What the server is told.
    pub fn told(&mut self, packets: &[ToServer]) {
        for words in packets.iter().filter_map(told) {
            self.say(words);
        }
    }

    /// Whether another line may be written; counts it.
    fn counts(&mut self) -> bool {
        let more = self.left > 0;
        self.left = self.left.saturating_sub(1);
        more
    }

    fn say(&mut self, words: String) {
        if self.counts() {
            tracing::info!("pause menu: {words}");
        }
    }
}

fn heard(event: &Event, way: Way) -> String {
    let how = match way {
        Way::Menu => "by the menu",
        Way::Control => "as a control",
    };
    match event {
        Event::Pressed { tab, row, version } => {
            format!("accept was heard {how}, in tab {tab} on row {row} (version {version})")
        }
        Event::Set {
            tab, row, value, ..
        } => format!("the player set row {row} of tab {tab} to {value}"),
        Event::NoButton { tab } => {
            format!("accept was heard {how}, in tab {tab} on no button of the page")
        }
        Event::Input { class } => format!("the menu heard an input of the class +{class:#X}"),
    }
}

/// The words for a packet of the pause menu's; none for any other.
fn told(packet: &ToServer) -> Option<String> {
    let what = match packet {
        ToServer::UiPauseOpened { page, serial } => {
            format!("page {page} (serial {serial}) is on screen")
        }
        ToServer::UiPauseClosed { page, reason } => format!("page {page} was left ({reason:?})"),
        ToServer::UiPauseSelected { page, serial, row } => {
            format!("row {row} of page {page} (serial {serial}) was pressed")
        }
        ToServer::UiPauseChanged {
            page, row, value, ..
        } => format!("row {row} of page {page} was set to {value}"),
        _ => return None,
    };
    Some(format!("the server is told: {what}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_has_so_many_lines_and_no_more() {
        let mut trail = Trail::default();
        assert!((0..MOST_LINES).all(|_| trail.counts()));
        assert!(!trail.counts());
        assert!(!trail.counts(), "nor later");
    }

    #[test]
    fn a_press_is_said_from_the_button_to_the_server() {
        let press = Event::Pressed {
            tab: 0,
            row: 2,
            version: 6,
        };
        assert_eq!(
            heard(&press, Way::Menu),
            "accept was heard by the menu, in tab 0 on row 2 (version 6)"
        );
        let selected = ToServer::UiPauseSelected {
            page: 4,
            serial: 9,
            row: 2,
        };
        assert_eq!(
            told(&selected).as_deref(),
            Some("the server is told: row 2 of page 4 (serial 9) was pressed")
        );
        let another = ToServer::UiUsed {
            id: 1,
            at: None,
            option: None,
        };
        assert_eq!(told(&another), None);
    }
}
