// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's clock on a server: shared while this game is in the server's world. The pause
//! menu and the map then keep the world running, and nothing slows time
//! (`romevi_game::clock`); offline, in the story and while joining, the game pauses and slows
//! as it always does. In a server's world the traffic lights take their phase from the server's
//! clock, so every game shows the same light at a junction at the same time; elsewhere from the
//! game's own. What the clock's hooks did is told in `framework.log`.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::clock::Hooked;
use romevi_game::image::Image;

use crate::platform::session::FrameView;

/// A refused pause token is logged at most this often: a menu asks again every frame while it
/// is refused.
const REFUSALS_EVERY: Duration = Duration::from_secs(10);
/// The game's own menu or pause (bit 0) and the map (bit 1), as `Image::native_ui` gives them.
const MENU_OR_MAP: u32 = 0b11;
/// How a refused call is marked in what the pause hook noted.
const REFUSED: &str = ", refused)";

/// What was last told in the log.
struct Told {
    /// Whether the clock was shared, as last told.
    shared: Option<bool>,
    /// When a refused pause token was last logged.
    refusal: Option<Instant>,
    /// When a slow-motion source was last kept at full speed.
    slowed: Option<Instant>,
}

static TOLD: Mutex<Told> = Mutex::new(Told {
    shared: None,
    refusal: None,
    slowed: None,
});

/// Whether the world's clock is shared this frame: online, and in the server's world.
fn shared(view: &FrameView) -> bool {
    view.me.is_some() && view.in_world
}

/// The clock the traffic lights take this frame: the server's while the world's clock is
/// shared and the views let this game reckon it, else none (the game timer's own).
fn lights_clock(view: &FrameView) -> Option<u32> {
    view.server_clock.filter(|_| shared(view))
}

/// Gives the traffic lights their clock, and tells the log, once, whether their read could be
/// pointed at the shared one.
fn lights(image: &Image, view: &FrameView) {
    match romevi_game::clock::lights(image, lights_clock(view)) {
        None => {}
        Some(Hooked::In) => tracing::info!("clock: the traffic lights read the server's clock"),
        Some(Hooked::FromBefore) => tracing::info!(
            "clock: the traffic lights read the server's clock (pointed there before a reload)"
        ),
        Some(Hooked::Not(why)) => tracing::warn!(
            "clock: the traffic lights keep this game's own clock ({why}); other games may show another phase"
        ),
    }
}

/// Of the pause calls noted since the last frame, those to log at `now`: every call, but
/// refused ones only if none was logged in the last [`REFUSALS_EVERY`]. Updates when one was.
fn worth_logging(calls: Vec<String>, refusal: &mut Option<Instant>, now: Instant) -> Vec<String> {
    let recent = refusal.is_some_and(|at| now.saturating_duration_since(at) < REFUSALS_EVERY);
    if recent {
        return calls
            .into_iter()
            .filter(|call| !call.ends_with(REFUSED))
            .collect();
    }
    if calls.iter().any(|call| call.ends_with(REFUSED)) {
        *refusal = Some(now);
    }
    calls
}

/// Each frame: says whether the clock is shared, and logs what the hooks did since the last.
pub(super) fn tick(image: &Image, view: &FrameView) {
    let shared = shared(view);
    romevi_game::clock::share(shared);
    lights(image, view);
    let Ok(mut told) = TOLD.lock() else { return };
    let now = Instant::now();
    if told.shared != Some(shared) {
        told.shared = Some(shared);
        if shared {
            tracing::info!(
                "clock: on the server, the world keeps running behind the pause menu and the map, and nothing slows time"
            );
        } else {
            tracing::info!("clock: not in a server's world; the game pauses and slows as usual");
        }
    }
    let calls = worth_logging(
        romevi_game::clock::pause_calls(image),
        &mut told.refusal,
        now,
    );
    if !calls.is_empty() {
        tracing::info!(
            "clock: pause tokens asked for [{}]; game menu or map open: {}",
            calls.join(", "),
            image.native_ui() & MENU_OR_MAP != 0
        );
    }
    if romevi_game::clock::slowing_kept_off() {
        let since = told.slowed.map(|at| now.saturating_duration_since(at));
        if romevi_game::clock::starts_a_hold(since) {
            tracing::info!(
                "clock: a menu, script, focus or the camera would have slowed time; kept at full speed"
            );
        }
        told.slowed = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::session::Status;
    use romevi_session::PlayerId;

    fn view(status: Status, me: Option<PlayerId>, in_world: bool) -> FrameView {
        FrameView {
            status,
            me,
            in_world,
            entities: Vec::new(),
            others: Vec::new(),
            server_clock: Some(SERVER_CLOCK),
            shared_clock: None,
        }
    }

    /// The server's clock in the tests' views.
    const SERVER_CLOCK: u32 = 46_500;

    #[test]
    fn the_lights_take_the_server_s_clock_only_in_its_world() {
        let me = Some(PlayerId::new(7));
        let online = Status::Online { player: 7 };
        assert_eq!(
            lights_clock(&view(online.clone(), me, true)),
            Some(SERVER_CLOCK)
        );
        assert_eq!(lights_clock(&view(online.clone(), me, false)), None);
        assert_eq!(lights_clock(&view(Status::Connecting, None, true)), None);
        let mut early = view(online, me, true);
        early.server_clock = None;
        assert_eq!(lights_clock(&early), None, "no view yet");
    }

    #[test]
    fn the_clock_is_shared_only_online_in_the_servers_world() {
        let me = Some(PlayerId::new(7));
        let online = Status::Online { player: 7 };
        assert!(shared(&view(online.clone(), me, true)));
        assert!(
            !shared(&view(online, me, false)),
            "joining: not in the world yet"
        );
        assert!(!shared(&view(Status::Connecting, None, false)));
        assert!(!shared(&view(Status::Offline("left".into()), None, true)));
    }

    #[test]
    fn refused_tokens_are_logged_at_most_every_ten_seconds() {
        let start = Instant::now();
        let mut refusal = None;
        let calls = || {
            vec![
                "title+0x2356a59 (kind 1, refused)".to_owned(),
                "title+0x100 (kind 2)".to_owned(),
            ]
        };
        assert_eq!(worth_logging(calls(), &mut refusal, start).len(), 2);
        assert_eq!(refusal, Some(start));
        let soon = start + Duration::from_secs(1);
        assert_eq!(
            worth_logging(calls(), &mut refusal, soon),
            ["title+0x100 (kind 2)"],
            "other callers are always told"
        );
        assert_eq!(refusal, Some(start));
        let later = start + REFUSALS_EVERY;
        assert_eq!(worth_logging(calls(), &mut refusal, later).len(), 2);
        assert_eq!(refusal, Some(later));
    }
}
