// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sight through the hub (`crate::world::sight`): the occluder boxes of server.toml, the console
//! and the resources, the resources' marks, and what the console's `visibility` prints.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use romevi_session::PlayerId;

use crate::app::Hub;
use crate::app::lobby::Seat;
use crate::config::occluder::OccluderLine;
use crate::world::rules::sight::{NotHidden, subject_of};
use crate::world::sight::boxes::Refused;
use crate::world::sight::pairs::Spent;
use crate::world::sight::scene::Ground;
use crate::world::sight::{Occluder, Subject};
use crate::world::views::Viewer;

/// What a refused box is told as.
pub(crate) fn refused_word(refused: Refused) -> &'static str {
    match refused {
        Refused::Shape => "shape",
        Refused::Name => "name",
        Refused::Limit => "limit",
        Refused::Full => "full",
    }
}

impl Hub {
    /// Box `line` of server.toml or the console, in every bucket.
    pub(crate) fn name_occluder(&self, line: &OccluderLine) -> Result<(), String> {
        let occluder = Occluder {
            center: line.center,
            size: line.size,
            heading: line.heading,
            bucket: None,
        };
        self.world(|world| world.name_occluder(&line.name, occluder))
            .map_err(|refused| match refused {
                Refused::Shape => format!(
                    "occluder {}: every side must be above 0 and at most {} m",
                    line.name,
                    crate::world::sight::boxes::MAX_SIDE
                ),
                Refused::Name => format!(
                    "an occluder's name is 1 to {} bytes",
                    crate::world::sight::boxes::MAX_NAME
                ),
                Refused::Limit | Refused::Full => format!(
                    "at most {} occluders in server.toml and on the console",
                    crate::world::sight::boxes::MAX_NAMED
                ),
            })
    }

    /// Box `name` of server.toml or the console removed: whether there was one.
    pub(crate) fn unname_occluder(&self, name: &str) -> bool {
        self.world(|world| world.unname_occluder(name))
    }

    /// The boxes of server.toml, put up when the server starts; one that is refused is logged.
    pub(crate) fn set_occluders(&self, lines: &[OccluderLine]) {
        for line in lines {
            if let Err(why) = self.name_occluder(line) {
                warn!("server", "[visibility.occluders.{}]: {why}", line.name);
            }
        }
    }

    /// A box of `resource`'s: its id, or why not (`shape`, `limit`).
    pub(crate) fn make_occluder(
        &self,
        resource: &str,
        occluder: Occluder,
    ) -> Result<u32, &'static str> {
        self.world(|world| world.make_occluder(resource, occluder))
            .map_err(refused_word)
    }

    /// `resource`'s box `id`, if it is there.
    pub(crate) fn occluder(&self, resource: &str, id: u32) -> Option<Occluder> {
        self.world(|world| world.sight.occluders.get(resource, id))
    }

    /// `resource`'s boxes' ids.
    pub(crate) fn occluder_ids(&self, resource: &str) -> Vec<u32> {
        self.world(|world| world.sight.occluders.ids(resource))
    }

    /// `resource`'s box `id` removed: whether it was there.
    pub(crate) fn remove_occluder(&self, resource: &str, id: u32) -> bool {
        self.world(|world| world.remove_occluder(resource, id))
    }

    /// `resource` makes player or entity `id` always shown, or lets go. False at the limit.
    pub(crate) fn set_always_shown(&self, resource: &str, id: u64, shown: bool) -> bool {
        self.world(|world| world.set_always_shown(subject_of(id), resource, shown))
    }

    /// Whether some resource holds player or entity `id` always shown.
    pub(crate) fn always_shown(&self, id: u64) -> bool {
        self.world(|world| world.sight.marks().always(subject_of(id)))
    }

    /// `resource` hides player or entity `id` from everyone, or lets go; or why not (`gone`,
    /// `limit`).
    pub(crate) fn set_hidden(
        &self,
        resource: &str,
        id: u64,
        hidden: bool,
    ) -> Result<(), &'static str> {
        self.world(|world| world.set_hidden(subject_of(id), resource, hidden))
            .map_err(|refused| match refused {
                NotHidden::Gone => "gone",
                NotHidden::Limit => "limit",
            })
    }

    /// Whether some resource hides player or entity `id`.
    pub(crate) fn is_hidden(&self, id: u64) -> bool {
        self.world(|world| world.is_hidden(subject_of(id)))
    }

    /// `resource` makes `subject` (a player's or entity's id) always or never shown to
    /// `viewer`, or leaves it to sight. False at the limit.
    pub(crate) fn set_shown_to(
        &self,
        resource: &str,
        (viewer, subject): (u64, u64),
        shown: Option<bool>,
    ) -> bool {
        let pair = (PlayerId::new(viewer), subject_of(subject));
        self.world(|world| world.set_shown_to(pair, resource, shown))
    }

    /// What resources set of `subject` for `viewer`.
    pub(crate) fn shown_to(&self, viewer: u64, subject: u64) -> Option<bool> {
        self.world(|world| {
            world
                .sight
                .marks()
                .shown_to(PlayerId::new(viewer), subject_of(subject))
        })
    }

    /// `resource` makes `viewer` see everything in range, or lets go. False at the limit.
    pub(crate) fn set_sees_all(&self, resource: &str, viewer: u64, all: bool) -> bool {
        self.world(|world| world.set_sees_all(PlayerId::new(viewer), resource, all))
    }

    /// Whether some resource lets `viewer` see everything in range.
    pub(crate) fn sees_all(&self, viewer: u64) -> bool {
        self.world(|world| world.sight.marks().sees_all(PlayerId::new(viewer)))
    }

    /// Whether `viewer`'s game is shown `target` (a player's or an entity's id) now.
    pub(crate) fn can_see(&self, viewer: u64, target: u64) -> bool {
        self.world(|world| world.can_see(PlayerId::new(viewer), subject_of(target)))
    }

    /// `visibility why <viewer> <target>`: the verdict and its reason.
    pub(crate) fn visibility_why(&self, viewer: u64, target: u64) -> String {
        let subject = subject_of(target);
        let (shown, reason) = self.world(|world| {
            let viewer = PlayerId::new(viewer);
            (world.can_see(viewer, subject), world.why(viewer, subject))
        });
        let what = match subject {
            Subject::Player(_) => format!("player {target}"),
            Subject::Entity(_) => format!("entity {target}"),
        };
        let verdict = if shown { "shown" } else { "not shown" };
        match reason {
            Some(reason) => format!("{what} is {verdict} to player {viewer}: {}", reason.word()),
            None => format!(
                "{what} is {verdict} to player {viewer}: not judged (out of range, another bucket, or nothing hides anything)"
            ),
        }
    }

    /// Who each seated player's game is shown now, by player, as their last view had it: what
    /// `Player.OnSightGained` and `Player.OnSightLost` are told from (`crate::world::sight::watch`).
    ///
    /// The viewers are read once the world's lock is let go: a view being made holds its viewer's
    /// lock, and nobody else may wait for that. They are the seats' own, not what the push streams
    /// were told ([`Hub::shown_players`]), which begins anew with every stream; a seat taken back on
    /// a new connection keeps what it had until its first view.
    pub(crate) fn sights(&self) -> BTreeMap<PlayerId, BTreeSet<PlayerId>> {
        let viewers: Vec<_> = self.world(|world| {
            let viewer = |(id, seat): (&PlayerId, &Seat)| (*id, Arc::clone(&seat.link.viewer));
            world.seats.iter().map(viewer).collect()
        });
        let shown = |(id, viewer): (PlayerId, Arc<Mutex<Viewer>>)| {
            let viewer = viewer.lock().unwrap_or_else(|e| e.into_inner());
            (id, viewer.sighted().clone())
        };
        viewers.into_iter().map(shown).collect()
    }

    /// What `visibility` prints: the boxes, what the views found and cost, and the cover checks.
    pub(crate) fn visibility_lines(&self) -> Vec<String> {
        let settings = self.sight_settings();
        let (boxes, spent, counts, ground) = self.world(|world| {
            let spent: Vec<Spent> = world
                .seats
                .values()
                .filter_map(|seat| Some(seat.link.viewer.lock().ok()?.sight_spent()))
                .collect();
            let ground = world.sight.ground().clone();
            (
                world.sight.occluders.counts(),
                spent,
                world.sight.counts,
                ground,
            )
        });
        let sum = |pick: fn(&Spent) -> u32| spent.iter().map(pick).sum::<u32>();
        vec![
            format!(
                "visibility  {}  (look-ahead {} ms, margin {} m, hold {} ms, near {} m, {} rays a view)",
                if settings.on { "on" } else { "off" },
                settings.lookahead.as_millis(),
                settings.margin,
                settings.hold.as_millis(),
                settings.near,
                settings.rays
            ),
            format!(
                "boxes       {} from server.toml and the console, {} from resources",
                boxes.0, boxes.1
            ),
            map_line(&ground),
            format!(
                "last views  {} pairs shown, {} hidden, {} rays, {} at the ray limit",
                sum(|spent| spent.shown),
                sum(|spent| spent.hidden),
                sum(|spent| spent.rays),
                spent.iter().filter(|spent| spent.capped).count()
            ),
            format!(
                "cover       hit_cover {:?}: {} hits refused, {} taken that refuse would refuse, {} players shielded from explosions",
                settings.hit_cover, counts.refused, counts.would_refuse, counts.shielded
            ),
        ]
    }
}

/// What `visibility` says of the baked map.
fn map_line(ground: &Ground) -> String {
    const MEGABYTE: usize = 1 << 20;
    let Some(map) = &ground.map else {
        return "map         none: only the boxes hide (see occlusion_map)".to_owned();
    };
    let (asked, marched) = ground.cells.as_ref().map_or((0, 0), |cells| cells.counts());
    format!(
        "map         {} · {} tiles · {} MB · ray cache {} MB, {} rays asked, {} marched",
        ground.source,
        map.known_tiles(),
        map.bytes().div_ceil(MEGABYTE),
        ground.cells.as_ref().map_or(0, |cells| cells.bytes()) / MEGABYTE,
        asked,
        marched
    )
}
