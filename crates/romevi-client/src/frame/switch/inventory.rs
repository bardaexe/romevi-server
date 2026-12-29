// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The single list the switch walks: every part of the framework that holds something of a
//! server, in the order the world is cleared for a reconnect (`crate::world::clear`), then the
//! rest. Each part puts the game back and forgets (`leave`), and says whether anything of a
//! server is still held (`holds`, for the census and the tests).

use crate::game::Game;
use crate::world;

/// One part of the framework that holds something of a server.
pub(crate) struct Part {
    pub(crate) name: &'static str,
    /// Put the game back and forget. Runs on the frame, inside the script thread.
    pub(crate) leave: fn(&Game),
    /// Whether anything of a server is still held.
    pub(crate) holds: fn() -> bool,
}

/// Parts that hold nothing of their own once their leave ran: their state lasts a frame, or
/// the game keeps nothing the framework could read back.
fn nothing_kept() -> bool {
    false
}

/// The parts, in the order their leave runs.
pub(crate) const PARTS: &[Part] = &[
    Part {
        name: "spawn",
        leave: world::spawn::leave,
        holds: world::spawn::holds,
    },
    Part {
        name: "sky camera",
        leave: world::sky::leave,
        holds: world::sky::holds,
    },
    Part {
        name: "look",
        leave: world::look::leave,
        holds: world::look::holds,
    },
    Part {
        name: "others",
        leave: world::others::leave,
        holds: world::others::holds,
    },
    Part {
        name: "combat",
        leave: crate::combat::leave::leave,
        holds: crate::combat::leave::holds,
    },
    Part {
        name: "vehicles",
        leave: world::vehicles::leave,
        holds: world::vehicles::holds,
    },
    Part {
        name: "marks",
        leave: world::marks::leave,
        holds: world::marks::holds,
    },
    Part {
        name: "particle effects",
        leave: world::particles::leave,
        holds: world::particles::holds,
    },
    Part {
        name: "peds",
        leave: world::peds::leave,
        holds: world::peds::holds,
    },
    Part {
        name: "map objects",
        leave: world::map_objects::leave,
        holds: world::map_objects::holds,
    },
    Part {
        name: "objects",
        leave: world::objects::leave,
        holds: world::objects::holds,
    },
    Part {
        name: "streets",
        leave: |_| world::streets::leave(),
        holds: world::streets::holds,
    },
    // A hosted event's script ends in the frames after: free roam sees to it.
    Part {
        name: "street events",
        leave: world::events::leave,
        holds: world::events::holds,
    },
    // The game's own UI resources opened: its clear and a closing tick are its undo. Its state
    // is behind GPL code this switch does not change, so nothing is read back.
    Part {
        name: "gameui",
        leave: |game| {
            crate::gameui::clear();
            crate::gameui::tick(game, false, false, None);
        },
        holds: nothing_kept,
    },
    Part {
        name: "places",
        leave: world::places::leave,
        holds: world::places::held,
    },
    Part {
        name: "systems",
        leave: world::systems::leave,
        holds: world::systems::holds,
    },
    Part {
        name: "phone",
        leave: world::phone::leave,
        holds: world::phone::holds,
    },
    Part {
        name: "animations",
        leave: |_| world::animations::clear(),
        holds: world::animations::holds,
    },
    Part {
        name: "interiors",
        leave: world::interiors::leave,
        holds: world::interiors::holds,
    },
    Part {
        name: "body poses",
        leave: world::body_poses::leave,
        holds: world::body_poses::holds,
    },
    Part {
        name: "attachments",
        leave: |_| world::attachments::clear(),
        holds: world::attachments::holds,
    },
    // Read by the parts above to undo: forgotten last.
    Part {
        name: "world settings",
        leave: |_| {
            crate::platform::shared_world::clear();
            crate::platform::features::clear();
            crate::platform::sky::clear();
        },
        holds: || {
            crate::platform::features::current().is_some()
                || crate::platform::shared_world::current().is_some()
                || crate::platform::sky::holds()
        },
    },
    // The game's wallet keeps what the last server put in it, as after a lost connection: the
    // next server writes its own.
    Part {
        name: "money",
        leave: |_| world::money::clear(),
        holds: nothing_kept,
    },
    Part {
        name: "sitting",
        leave: |_| world::sitting::clear(),
        holds: nothing_kept,
    },
    // A face's clip ends by itself.
    Part {
        name: "talking",
        leave: |_| world::talking::clear(),
        holds: world::talking::holds,
    },
    Part {
        name: "roll",
        leave: |_| world::roll::clear(),
        holds: world::roll::holds_aim,
    },
    // Given back over frames ([`give_back`]).
    Part {
        name: "attributes",
        leave: |_| world::attributes::clear(),
        holds: world::attributes::holds,
    },
    Part {
        name: "map parts",
        leave: |_| world::map_parts::clear(),
        holds: world::map_parts::holds,
    },
    Part {
        name: "map bounds",
        leave: world::map_bounds::leave,
        holds: world::map_bounds::holds,
    },
    Part {
        name: "scenery",
        leave: |_| world::scenery::clear(),
        holds: world::scenery::holds,
    },
    Part {
        name: "spectate",
        leave: |game| {
            world::spectate::clear();
            world::spectate::tick(game, false);
        },
        holds: world::spectate::holds,
    },
    Part {
        name: "photo camera",
        leave: world::photo_camera::leave,
        holds: world::photo_camera::holds,
    },
    Part {
        name: "condition",
        leave: world::condition::leave,
        holds: world::condition::holds,
    },
    Part {
        name: "tank",
        leave: |_| world::vehicles::tank::clear(),
        holds: world::vehicles::tank::holds,
    },
    Part {
        name: "player",
        leave: super::player::leave,
        holds: nothing_kept,
    },
    // Given back over frames ([`give_back`]).
    Part {
        name: "weapons",
        leave: super::weapons::leave,
        holds: super::weapons::holds,
    },
    Part {
        name: "screen",
        leave: super::player::screen,
        holds: nothing_kept,
    },
    // What the session's thread ran (telemetry, voice, prompts, plates, the radio, the
    // recorder): its teardown ends them when the old session leaves.
    Part {
        name: "session",
        leave: |_| {},
        holds: || crate::platform::session::current().is_some(),
    },
    Part {
        name: "guard words",
        leave: |_| crate::platform::guard::clear(),
        holds: crate::platform::guard::holds,
    },
    // The old session unloads its pages and ends the permissions' thread before it says it ended;
    // this part makes sure of both, before the next server's pages show.
    Part {
        name: "pages",
        leave: |_| {},
        holds: || !crate::pages::host::pages().is_empty(),
    },
    // The open app's page is not one of those: it is a view of its own.
    Part {
        name: "phone apps",
        leave: |_| crate::pages::phone_apps::clear(),
        holds: crate::pages::phone_apps::holds,
    },
    Part {
        name: "console sign-in",
        leave: |_| crate::pages::console::clear(),
        holds: crate::pages::console::holds,
    },
    Part {
        name: "permissions",
        leave: |_| crate::pages::permissions::clear(),
        holds: crate::pages::permissions::holds,
    },
    // The old session ends its recordings, unsent, before it says it ended; this part makes sure that none
    // goes on into the next server.
    Part {
        name: "recordings",
        leave: |_| crate::capture::clear(),
        holds: crate::capture::holds,
    },
    // Their files are forgotten and the movies go off the screen; the game's own loader lets them
    // go in the frames after.
    Part {
        name: "game movies",
        leave: |_| crate::gfx::clear(),
        holds: crate::gfx::holds,
    },
    // Resources' texts on the screen: forgotten, the next frame draws none.
    Part {
        name: "screen text",
        leave: |_| crate::ingame::screen_text::clear(),
        holds: crate::ingame::screen_text::holds,
    },
    Part {
        name: "resources",
        leave: |_| {},
        holds: || {
            crate::ingame::scripts::running()
                || crate::pages::dui::any()
                || crate::game::natives::keeps_handles()
        },
    },
    Part {
        name: "model screens",
        leave: world::model_screens::leave,
        holds: world::model_screens::holds,
    },
    Part {
        name: "registry",
        leave: |_| {},
        holds: world::registry::any,
    },
    // A streamed file stays given until the game ends: a switch after one restarts.
    Part {
        name: "assets",
        leave: |_| {},
        holds: crate::assets::gave_anything,
    },
];

/// Once a frame while the world is put back: the parts that give the game back a few things a
/// frame.
pub(crate) fn give_back(game: &Game) {
    world::attributes::tick(game);
    world::map_parts::tick(game);
    world::scenery::tick(game, None);
    world::look::give_back(game);
    world::systems::give_back(game);
    super::weapons::tick(game);
}

/// Whether [`give_back`] has more to do.
pub(crate) fn giving_back() -> bool {
    world::attributes::holds()
        || world::map_parts::holds()
        || world::scenery::holds()
        || world::look::giving_back()
        || world::systems::giving_back()
        || super::weapons::holds()
}

/// The parts that still hold something of a server, by name.
pub(crate) fn holding() -> Vec<&'static str> {
    PARTS
        .iter()
        .filter(|part| (part.holds)())
        .map(|part| part.name)
        .collect()
}
