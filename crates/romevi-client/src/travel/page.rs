//! The page that draws the prompt and the black of a trip: one of the framework's own, shown the
//! first time something is to be drawn. It never takes the keyboard or the mouse. The game sends
//! it the whole state in one message, when it changes and again every second while anything
//! shows, so a page that loaded late catches up; the page calls nothing back.

use std::time::{Duration, Instant};

use romevi_session::packet::ToClient;
use serde_json::{Value, json};

use super::RESOURCE;
use super::offer::View;
use crate::nui::Builtin;

/// The key drawn for the interact button: the launcher's default for it.
const KEY: &str = "F";
/// How often the state is sent again while anything shows.
const AGAIN: Duration = Duration::from_secs(1);

static PAGE: Builtin = Builtin {
    resource: RESOURCE,
    files: &[("index.html", include_bytes!("../../assets/travel.html"))],
};

/// The page's message: the prompt (or none) and whether the screen is black.
pub(crate) fn message(view: Option<&View>, black: bool) -> Value {
    let prompt = view.map(|view| {
        json!({
            "place": view.place,
            "choices": view.choices,
            "chosen": view.chosen,
            "holding": view.holding,
            "blocked": view.blocked,
            "key": KEY,
        })
    });
    json!({ "type": "state", "prompt": prompt, "black": black })
}

/// The page, from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct Page {
    started: bool,
    off: bool,
    last: Option<Value>,
    sent: Option<Instant>,
}

impl Page {
    /// Pages cannot be shown in this game: fast travel is off for the session.
    pub(crate) fn off(&self) -> bool {
        self.off
    }

    /// What to send now, if anything: a message that changed, or the same again a second after
    /// the last while it shows something.
    fn next(&mut self, now: Instant, message: Value, shows: bool) -> Option<Value> {
        let changed = self.last.as_ref() != Some(&message);
        let again = shows
            && self
                .sent
                .is_none_or(|sent| now.saturating_duration_since(sent) >= AGAIN);
        if !changed && !again {
            return None;
        }
        self.last = Some(message.clone());
        self.sent = Some(now);
        Some(message)
    }

    /// Draw the prompt and the black. `false` when pages cannot be shown here (then fast travel
    /// is off).
    pub(crate) fn draw(&mut self, now: Instant, view: Option<&View>, black: bool) -> bool {
        if self.off {
            return false;
        }
        let shows = view.is_some() || black;
        if !self.started {
            if !shows {
                return true;
            }
            if !crate::nui::show_builtin(&PAGE) {
                tracing::warn!("travel: pages cannot be shown in this game; fast travel is off");
                self.off = true;
                return false;
            }
            self.started = true;
        }
        if let Some(data) = self.next(now, message(view, black), shows) {
            crate::nui::deliver(ToClient::NuiMessage {
                resource: RESOURCE.into(),
                data,
            });
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> View {
        View {
            place: "Pegassi Residences",
            choices: vec!["Penthouse, upper floor", "Lobby"],
            chosen: 1,
            holding: true,
            blocked: None,
        }
    }

    #[test]
    fn the_message_carries_the_whole_state() {
        assert_eq!(
            message(Some(&view()), false),
            json!({
                "type": "state",
                "prompt": {
                    "place": "Pegassi Residences",
                    "choices": ["Penthouse, upper floor", "Lobby"],
                    "chosen": 1,
                    "holding": true,
                    "blocked": null,
                    "key": "F"
                },
                "black": false
            })
        );
        assert_eq!(
            message(None, true),
            json!({ "type": "state", "prompt": null, "black": true })
        );
        let blocked = View {
            blocked: Some("Not during a fight"),
            holding: false,
            ..view()
        };
        assert_eq!(
            message(Some(&blocked), false)["prompt"]["blocked"],
            "Not during a fight"
        );
    }

    #[test]
    fn the_state_is_sent_when_it_changes_and_each_second_while_it_shows() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut page = Page::default();
        let shown = message(Some(&view()), false);
        assert!(page.next(at(0), shown.clone(), true).is_some());
        assert!(page.next(at(16), shown.clone(), true).is_none());
        assert!(page.next(at(999), shown.clone(), true).is_none());
        assert!(page.next(at(1000), shown.clone(), true).is_some());
        // Gone: said once, then nothing while nothing shows.
        let gone = message(None, false);
        assert!(page.next(at(1100), gone.clone(), false).is_some());
        assert!(page.next(at(3000), gone.clone(), false).is_none());
        // A change is sent at once.
        assert!(page.next(at(3016), message(None, true), true).is_some());
    }

    #[test]
    fn the_page_draws_a_state_message_and_loads_nothing_from_outside() {
        let html = std::str::from_utf8(PAGE.files[0].1).unwrap();
        assert!(!html.is_empty());
        assert!(!html.contains("http"), "no address in the page");
        assert!(!html.contains("@import") && !html.contains("url("));
        assert!(html.contains("addEventListener('message'"));
        assert!(html.contains("data.type === 'state'"));
        assert!(html.contains("state.black") && html.contains("state.prompt"));
        // It never takes the mouse.
        assert!(html.contains("pointer-events: none"));
    }
}
