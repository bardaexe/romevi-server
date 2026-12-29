// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which DUIs nobody can see now: behind the camera, too far away, or on no surface. Their host is
//! told, and paints them now and then instead of up to 60 times a second; their pages, sound and
//! scripts go on. One that shows again is painted at its full rate at once, and a little before:
//! what is just beside the picture counts as seen.

use std::time::{Duration, Instant};

use super::space::{View, nearly_shows};
use super::{Dui, duis, model_screen, phone};

/// A DUI that went out of sight is painted on this long: the player may only have looked about.
const LINGERS: Duration = Duration::from_secs(1);

impl Dui {
    /// Whether nobody can see its surfaces at `now`, seen from `view`.
    fn out_of_sight(&mut self, view: &View, now: Instant) -> bool {
        if self.surfaces.values().any(|quad| nearly_shows(view, quad)) {
            self.showed = Some(now);
        }
        self.showed
            .is_none_or(|at| now.saturating_duration_since(at) >= LINGERS)
    }
}

/// Once a frame: each DUI's host is told whether it is seen. One on the phone or on a model's own
/// screen, and the one the player uses, always is; so are all while nothing says where the camera
/// is.
pub(super) fn tick() {
    let view = crate::pages::compose::world_seen().flatten();
    let used = crate::pages::host::focused_view();
    let claimed = model_screen::claimed();
    let now = Instant::now();
    for (id, dui) in duis().iter_mut() {
        let elsewhere = used == Some(*id) || phone::is_on(*id) || claimed.contains(id);
        let out = view.is_some_and(|view| dui.out_of_sight(&view, now));
        dui.memory.0.set_unseen(out && !elsewhere);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use romevi_nui::shm::Shared;
    use romevi_session::nui::dui::{Picture, Quad};

    use super::super::Memory;
    use super::*;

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

    /// A DUI on a surface 1 x 1 m at `position`, facing south; on none without one.
    fn dui(position: Option<[f32; 3]>) -> Dui {
        let quad = |position| Quad {
            position,
            rotation: [0.0, 0.0, 180.0],
            width: 1.0,
            height: 1.0,
        };
        Dui {
            resource: "bank".into(),
            page: "a.html".into(),
            picture: Picture {
                width: 64,
                height: 64,
                transparent: false,
                fps: 30,
            },
            memory: Arc::new(Memory(Shared::create_sized(64, 64).unwrap())),
            turned: false,
            surfaces: position
                .map(|position| ("wall".to_owned(), quad(position)))
                .into_iter()
                .collect::<BTreeMap<_, _>>(),
            held: false,
            showed: None,
        }
    }

    #[test]
    fn a_page_out_of_the_picture_is_out_of_sight_but_not_one_just_beside_it() {
        let now = Instant::now();
        let out = |position| dui(position).out_of_sight(&view(), now);
        assert!(!out(Some([0.0, 5.0, 0.0])));
        // Its near edge is 6 m aside, where the picture ends at 5 m.
        assert!(!out(Some([6.5, 5.0, 0.0])));
        assert!(out(Some([12.0, 5.0, 0.0])));
        assert!(out(Some([0.0, -5.0, 0.0])), "behind the camera");
        assert!(out(Some([0.0, 500.0, 0.0])), "too far away to be drawn");
        assert!(out(None), "on no surface");
    }

    #[test]
    fn a_page_that_went_out_of_sight_is_painted_a_while_longer() {
        let now = Instant::now();
        let mut dui = dui(Some([0.0, 5.0, 0.0]));
        assert!(!dui.out_of_sight(&view(), now));
        let away = View {
            forward: [0.0, -1.0, 0.0],
            right: [-1.0, 0.0, 0.0],
            ..view()
        };
        assert!(!dui.out_of_sight(&away, now + LINGERS / 2));
        assert!(dui.out_of_sight(&away, now + LINGERS));
        assert!(!dui.out_of_sight(&view(), now + LINGERS));
    }
}
