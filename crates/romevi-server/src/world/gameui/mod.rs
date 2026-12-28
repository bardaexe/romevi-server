// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own UI for server resources (`Interaction`, `Menu`, `Dialog`, `player:Notify`;
//! their Lua is `romevi-script`'s `api/interaction.lua`, `menu.lua`, `dialog.lua` and
//! `notice.lua`, their primitives `resources/api/`): one registry of what the resources
//! asked to show, what each player's game was sent, and the checks of what the games report.
//!
//! The game shows and reports; the server decides. A game reports "interaction `id` was used",
//! "row `n` of the menu of opening `serial` was chosen" or "dialog `id` was answered `n`"; the
//! registry raises a hook only when that holds against what it sent and the world as the server
//! sees it ([`Registry::used`], [`Registry::selected`], [`Registry::answered`]). Nothing a menu
//! shows (a price, an item) comes back from the game.
//!
//! The registry is plain logic over a [`View`] of the world (players' places, life, buckets;
//! entities' places), so it is tested without a server. The resources' host drives it: the
//! scripts' calls, the games' packets, a maintain step every [`MAINTAIN_EVERY`]; what it wants
//! sent is taken with [`Registry::take_out`] and what resources should hear with
//! [`Registry::take_fired`].
//!
//! Here: the world as the registry sees it (`view`), the registry and what it hands out
//! (`registry`), and its parts: `interactions` (what resources made), `faces` (what each game is
//! sent of them), `asking` (an option's `canInteract`), `uses` (a press, the list of options),
//! `menus`, `dialogs`, `notices`, `pause` (the pause menu's entries and pages) and `switcher` (the
//! characters a player may switch to).
mod asking;
mod dialogs;
mod faces;
mod interactions;
mod menus;
mod notices;
pub(crate) mod pause;
mod registry;
pub(crate) mod switcher;
#[cfg(test)]
mod tests;
mod uses;
mod view;

use std::time::Duration;

use crate::config::{Setting, Takes, Value, place};

pub(crate) use asking::{ASK_TIME, AskKey, Question};
pub(crate) use interactions::{Choice, Every, On, Spec};
pub(crate) use menus::Anchor;
pub(crate) use registry::{ACTION, CAN_INTERACT, Fired, Refused, Registry, option_args};
pub(crate) use view::{EntityView, Nearby, PlayerView, View};

/// How often the host runs [`Registry::maintain`].
pub(crate) const MAINTAIN_EVERY: Duration = Duration::from_millis(100);
/// The interactions a game is sent: those within this many metres of its player.
pub(crate) const STREAM_RADIUS: f32 = 60.0;
/// How far past an interaction's radius a use still counts (the server's place for a player
/// lags their game's).
pub(crate) const USE_SLACK: f32 = 2.0;
/// The shortest time between two uses of one interaction by one player.
pub(crate) const MIN_USE_GAP: Duration = Duration::from_millis(250);
/// How far past an option's radius a player is when its resource is first asked whether it is
/// for them: far enough that the answer is there when they arrive.
pub(crate) const ASK_AHEAD: f32 = 4.0;
/// How often a resource is asked again about an option while the player stays near.
pub(crate) const ASK_EVERY: Duration = Duration::from_secs(1);
/// The same for one on a model's objects: the server doesn't know who is near one, so it asks
/// about everyone.
pub(crate) const ASK_MODELS_EVERY: Duration = Duration::from_secs(5);
/// The same after its function failed.
pub(crate) const ASK_FAILED_EVERY: Duration = Duration::from_secs(10);
/// How far a player may go from where a menu hangs before it closes.
pub(crate) const MENU_REACH: f32 = 5.0;
/// Highlight reports a player's game may make in a second.
pub(crate) const HIGHLIGHTS_PER_SECOND: usize = 5;
/// Notices a player may be sent in a second.
pub(crate) const NOTICES_PER_SECOND: usize = 10;
/// The interactions a server has at most, and one resource, unless `interaction_limit` and
/// `interaction_resource_limit` say otherwise.
pub(crate) const DEFAULT_LIMIT: usize = 2048;
pub(crate) const DEFAULT_RESOURCE_LIMIT: usize = 256;
/// The most either setting takes.
pub(crate) const MAX_LIMIT: usize = 65_536;

/// The settings of interactions: how many the server, and one resource, may have.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        "interaction_limit",
        place("resources", "interaction_limit"),
        Takes::Whole(0, MAX_LIMIT as u64, ""),
        Value::Whole(DEFAULT_LIMIT as u64),
        module_path!(),
    ),
    Setting::live(
        "interaction_resource_limit",
        place("resources", "interaction_resource_limit"),
        Takes::Whole(0, MAX_LIMIT as u64, ""),
        Value::Whole(DEFAULT_RESOURCE_LIMIT as u64),
        module_path!(),
    ),
];
