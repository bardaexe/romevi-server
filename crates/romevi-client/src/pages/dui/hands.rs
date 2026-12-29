// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's hands on a page in the world (`dui:SetFocus`): which spot of it the mouse points
//! at, and when it loses them because the player could not use it any more.
//!
//! What stands between the camera and the page does not stop the mouse. The cursor is always seen,
//! and in the third person the player's own body covers a part of the page they stand at: a
//! button under it must still take the click.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_nui::ipc::PHONE_VIEW;
use serde_json::json;

use super::space::{View, hit, project};
use super::{Dui, duis};
use crate::game::{Game, native};

/// A page that has the focus and is not seen for this long loses it.
const UNSEEN_MOST: Duration = Duration::from_secs(2);

/// A spot of a DUI's page.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    /// The surface it is on.
    pub(crate) surface: String,
    /// Where, in the page's pixels.
    pub(crate) at: (f32, f32),
}

/// The spot of DUI `id`'s page at a point of the picture (`share` of it from its left and its top)
/// seen from `view`. `held`: a button is held that went down on this surface; then the mouse stays
/// on it, at its edge when it is beside it.
pub(crate) fn pointed(id: u32, view: &View, share: (f32, f32), held: Option<&str>) -> Option<Spot> {
    duis()
        .get(&id)
        .filter(|dui| !dui.held)
        .and_then(|dui| dui.spot(view, share, held))
}

impl Dui {
    fn spot(&self, view: &View, share: (f32, f32), held: Option<&str>) -> Option<Spot> {
        let (surface, hit) = if let Some(held) = held {
            let quad = self.surfaces.get(held)?;
            (held, hit(view, quad, share)?)
        } else {
            // Of two surfaces behind each other the nearer one.
            self.surfaces
                .iter()
                .filter(|(_, quad)| project(view, quad).is_some())
                .filter_map(|(name, quad)| Some((name.as_str(), hit(view, quad, share)?)))
                .filter(|(_, hit)| hit.is_on())
                .min_by(|(_, one), (_, other)| one.ahead.total_cmp(&other.ahead))?
        };
        // The last pixel is one before the size.
        let pixel = |share: f32, size: u32| (share * size as f32).clamp(0.0, size as f32 - 1.0);
        Some(Spot {
            surface: surface.to_owned(),
            at: (
                pixel(hit.at.0, self.picture.width),
                pixel(hit.at.1, self.picture.height),
            ),
        })
    }

    /// Whether any of it shows from `view`.
    fn shows(&self, view: &View) -> bool {
        self.surfaces
            .values()
            .any(|quad| project(view, quad).is_some())
    }
}

/// Since when the page that has the focus is not seen.
#[derive(Default)]
struct Unseen(Option<Instant>);

impl Unseen {
    /// Whether the page that has the focus, `seen` at `now` or not, is to lose it.
    fn too_long(&mut self, seen: bool, now: Instant) -> bool {
        if seen {
            self.0 = None;
            return false;
        }
        let since = *self.0.get_or_insert(now);
        now.saturating_duration_since(since) >= UNSEEN_MOST
    }
}

static UNSEEN: Mutex<Unseen> = Mutex::new(Unseen(None));

/// The game shows its idle camera, which looks away from the page, when the player did nothing for
/// about 45 seconds (seen in the game), and what a page takes is nothing to it. So this often it is
/// told of a move, too small and short to be seen: looking about does not count for it.
const STIR_EVERY: Duration = Duration::from_secs(20);
/// `INPUT_MOVE_UD`: walk forward (below 0) or back.
const MOVE_FORWARD: u32 = 0xFDA8_3190;
/// How far the stick is moved for it, of 1: the idle camera ends, and the player does not step.
/// Forward, for should the player turn, it is to where the camera looks: to the page.
const STIR: f32 = -0.002;

/// The moves the game is told of while a page in the world has the focus.
#[derive(Default)]
struct Stirred {
    last: Option<Instant>,
    /// The stick is still to be let go: while the player's own input is held back, nothing else
    /// takes the value away again.
    held: bool,
}

impl Stirred {
    /// Where the stick is put in the frame at `now`, if anywhere.
    fn stick(&mut self, now: Instant) -> Option<f32> {
        if std::mem::take(&mut self.held) {
            return Some(0.0);
        }
        let due = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= STIR_EVERY);
        due.then(|| {
            *self = Self {
                last: Some(now),
                held: true,
            };
            STIR
        })
    }
}

static STIRRED: Mutex<Stirred> = Mutex::new(Stirred {
    last: None,
    held: false,
});

/// Once a frame: a page in the world that has the focus loses it when the player dies, and when it
/// is out of sight or too far away to be drawn.
pub(super) fn tick(game: &Game) {
    let mut unseen = UNSEEN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(id) = crate::pages::host::focused_view() else {
        unseen.0 = None;
        *STIRRED.lock().unwrap_or_else(|e| e.into_inner()) = Stirred::default();
        return;
    };
    let stick = STIRRED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .stick(Instant::now());
    if let Some(stick) = stick {
        game.run(
            native!("SET_CONTROL_VALUE_NEXT_FRAME"),
            &[json!(0), json!(MOVE_FORWARD), json!(stick)],
        );
    }
    let view = crate::pages::compose::world_seen().flatten();
    let seen = if id == PHONE_VIEW {
        crate::platform::phone_screen::out()
    } else {
        view.is_some_and(|view| duis().get(&id).is_some_and(|dui| dui.shows(&view)))
    };
    let why = if unseen.too_long(seen, Instant::now()) {
        "It is out of sight"
    } else if dead(game) {
        "The player died"
    } else {
        return;
    };
    unseen.0 = None;
    crate::pages::host::take_from_views(why);
}

fn dead(game: &Game) -> bool {
    game.entity(native!("PLAYER_PED_ID"), &[])
        .is_some_and(|ped| game.bool(native!("IS_PED_DEAD_OR_DYING"), &[ped, json!(true)]))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use romevi_nui::shm::Shared;
    use romevi_session::nui::dui::{Picture, Quad};

    use super::super::Memory;
    use super::*;

    const MIDDLE: (f32, f32) = (0.5, 0.5);
    /// Right of the page's edge in the picture below.
    const BESIDE: (f32, f32) = (0.95, 0.5);

    /// Looks north from the origin; the picture's edge is a metre aside a metre ahead.
    fn view() -> View {
        View {
            position: [0.0; 3],
            right: [1.0, 0.0, 0.0],
            forward: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            half: [1.0, 1.0],
        }
    }

    /// Four metres wide and two high, `ahead` metres north, its page facing `heading`.
    fn quad(ahead: f32, heading: f32) -> Quad {
        Quad {
            position: [0.0, ahead, 0.0],
            rotation: [0.0, 0.0, heading],
            width: 4.0,
            height: 2.0,
        }
    }

    fn page(surfaces: &[(&str, Quad)]) -> Dui {
        Dui {
            resource: "bank".into(),
            page: "a.html".into(),
            picture: Picture {
                width: 400,
                height: 100,
                transparent: false,
                fps: 30,
            },
            memory: Arc::new(Memory(Shared::create_sized(400, 100).unwrap())),
            turned: false,
            surfaces: surfaces
                .iter()
                .map(|(name, quad)| ((*name).to_owned(), *quad))
                .collect::<BTreeMap<_, _>>(),
            held: false,
            watched: Default::default(),
        }
    }

    #[test]
    fn the_mouse_is_on_the_nearest_front_and_a_drag_stays_on_its_surface() {
        let both = page(&[
            ("front", quad(5.0, 180.0)),
            ("back", quad(5.0, 0.0)),
            ("far", quad(9.0, 180.0)),
        ]);
        let spot = both.spot(&view(), MIDDLE, None).unwrap();
        assert_eq!(spot.surface, "front");
        assert!((spot.at.0 - 200.0).abs() < 0.1 && (spot.at.1 - 50.0).abs() < 0.1);
        assert_eq!(both.spot(&view(), BESIDE, None), None);
        // Held, it stays at the edge; a surface that went holds nothing.
        let dragged = both.spot(&view(), BESIDE, Some("front")).unwrap();
        assert_eq!(dragged.at.0, 399.0);
        assert_eq!(both.spot(&view(), MIDDLE, Some("gone")), None);
        // Past the distance it is drawn at, there is nothing to click.
        let away = page(&[("front", quad(100.0, 180.0))]);
        assert_eq!(away.spot(&view(), MIDDLE, None), None);
        assert!(both.shows(&view()) && !away.shows(&view()));
    }

    #[test]
    fn the_game_hears_of_a_move_at_once_and_then_now_and_again() {
        assert_eq!(MOVE_FORWARD, romevi_natives::joaat("INPUT_MOVE_UD"));
        let start = Instant::now();
        let mut stirred = Stirred::default();
        assert_eq!(stirred.stick(start), Some(STIR));
        // Let go in the next frame, once.
        assert_eq!(stirred.stick(start), Some(0.0));
        assert_eq!(stirred.stick(start + STIR_EVERY / 2), None);
        assert_eq!(stirred.stick(start + STIR_EVERY), Some(STIR));
        assert_eq!(stirred.stick(start + STIR_EVERY), Some(0.0));
        assert_eq!(stirred.stick(start + STIR_EVERY), None);
    }

    #[test]
    fn a_page_out_of_sight_loses_the_focus_after_a_moment() {
        let start = Instant::now();
        let mut unseen = Unseen::default();
        let short = UNSEEN_MOST - Duration::from_millis(1);
        assert!(!unseen.too_long(false, start));
        assert!(!unseen.too_long(false, start + short));
        // Seen again: it starts over.
        assert!(!unseen.too_long(true, start + short));
        assert!(!unseen.too_long(false, start + UNSEEN_MOST));
        assert!(unseen.too_long(false, start + UNSEEN_MOST * 2));
    }
}
