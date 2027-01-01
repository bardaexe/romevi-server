// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' animations (`player:PlayAnimation`; its Lua is `romevi-script`'s `api/animation.lua`).
//!
//! The server keeps one animation a player, the resource that asked for it and when it started.
//! It is ordered (`Order::Animation`) to the player's own game and to every game whose player is
//! in the world; a game whose player enters the world later is sent every animation still
//! playing, with how long it has played. An animation ends when a resource stops it, its
//! duration passed, its resource stopped, or its player died, spawned again or left.
use super::{Book, Players, book, player_id};
use romevi_script::mlua;
use romevi_session::clip::{Clip, DEFAULT_BLEND_MS, phase_units, rate_units};
use romevi_session::order::{Animation, Order};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// An animation a resource asked a player's ped to play.
#[derive(Clone, Debug)]
pub(super) struct Playing {
    pub dictionary: String,
    pub clip: String,
    pub body: Clip,
    pub ai_flags: u32,
    pub ik_flags: u32,
    /// How long it blends in and out, in milliseconds.
    pub blend_in_ms: u16,
    pub blend_out_ms: u16,
    /// The 32-bit hash of the bone filter that keeps the clip to some bones; 0 for none.
    pub filter: u32,
    /// Milliseconds; -1 for as long as the clip lasts (or until stopped, when it loops).
    pub duration: i32,
    pub since: Instant,
    /// The resource that asked for it.
    pub resource: String,
}

impl Playing {
    /// Whether its duration has passed by `now`.
    fn over(&self, now: Instant) -> bool {
        u64::try_from(self.duration)
            .is_ok_and(|duration| now.duration_since(self.since) >= Duration::from_millis(duration))
    }

    /// The order that shows it on player `player`'s ped, at `now`.
    fn order(&self, player: u64, now: Instant) -> Order {
        let elapsed = now.duration_since(self.since).as_millis();
        Order::Animation(Animation {
            player,
            clip: Some(self.body),
            ai_flags: self.ai_flags,
            ik_flags: self.ik_flags,
            blend_in_ms: self.blend_in_ms,
            blend_out_ms: self.blend_out_ms,
            filter: self.filter,
            duration: self.duration,
            elapsed: u32::try_from(elapsed).unwrap_or(u32::MAX),
        })
    }
}

/// The order that stops player `player`'s animation.
fn stop_order(player: u64) -> Order {
    Order::Animation(Animation {
        player,
        clip: None,
        ai_flags: 0,
        ik_flags: 0,
        blend_in_ms: DEFAULT_BLEND_MS,
        blend_out_ms: DEFAULT_BLEND_MS,
        filter: 0,
        duration: 0,
        elapsed: 0,
    })
}

impl Book {
    /// The games an animation of `player` is shown in: theirs, and every one in the world.
    fn audience(&self, player: u64) -> Vec<u64> {
        let mut games: Vec<u64> = self.spawned.iter().copied().collect();
        if !games.contains(&player) {
            games.push(player);
        }
        games
    }

    /// Player `player` plays `playing`, in place of what they played.
    pub(super) fn play(&mut self, player: u64, playing: Playing) {
        let order = playing.order(player, playing.since);
        for game in self.audience(player) {
            self.order(game, order.clone());
        }
        self.animations.insert(player, playing);
    }

    /// Player `player`'s animation stops; whether they had one playing.
    pub(super) fn stop_animation(&mut self, player: u64) -> bool {
        let Some(playing) = self.animations.remove(&player) else {
            return false;
        };
        let was_playing = !playing.over(Instant::now());
        for game in self.audience(player) {
            self.order(game, stop_order(player));
        }
        was_playing
    }

    /// Player `viewer` entered the world: their game is sent every animation still playing.
    pub(super) fn show_animations(&mut self, viewer: u64) {
        let now = Instant::now();
        self.animations.retain(|_, playing| !playing.over(now));
        let orders: Vec<Order> = self
            .animations
            .iter()
            .filter(|(player, _)| **player != viewer)
            .map(|(player, playing)| playing.order(*player, now))
            .collect();
        for order in orders {
            self.order(viewer, order);
        }
    }

    /// Resource `name` stopped: the animations it started stop.
    pub(super) fn stop_animations_of(&mut self, name: &str) {
        let players: Vec<u64> = self
            .animations
            .iter()
            .filter(|(_, playing)| playing.resource == name)
            .map(|(player, _)| *player)
            .collect();
        for player in players {
            self.stop_animation(player);
        }
    }

    /// The dictionary and clip player `player` plays now, if any.
    pub(super) fn playing(&self, player: u64) -> Option<(String, String)> {
        self.animations
            .get(&player)
            .filter(|playing| !playing.over(Instant::now()))
            .map(|playing| (playing.dictionary.clone(), playing.clip.clone()))
    }
}

/// What a script gave `setPlayerAnimation` as its options (checked by `api/animation.lua`).
struct Chosen {
    flags: u32,
    ai_flags: u32,
    ik_flags: u32,
    duration: i32,
    rate: f32,
    phase: f32,
    blend_in_ms: u16,
    blend_out_ms: u16,
    filter: u32,
}

impl Chosen {
    fn read(options: &mlua::Table) -> mlua::Result<Self> {
        Ok(Self {
            flags: options.get("flags")?,
            ai_flags: options.get("aiFlags")?,
            ik_flags: options.get("ikFlags")?,
            duration: options.get("duration")?,
            rate: options.get("rate")?,
            phase: options.get("phase")?,
            blend_in_ms: options.get("blendInDuration")?,
            blend_out_ms: options.get("blendOutDuration")?,
            filter: options.get("filter")?,
        })
    }

    /// The animation of `dictionary` and `clip` these options play, asked by `resource` now.
    fn playing(self, dictionary: String, clip: String, resource: String) -> Playing {
        let body = Clip {
            phase: phase_units(self.phase),
            rate: rate_units(self.rate),
            ..Clip::script(
                romevi_natives::joaat(&dictionary),
                romevi_natives::joaat(&clip),
                self.flags,
            )
        };
        Playing {
            dictionary,
            clip,
            body,
            ai_flags: self.ai_flags,
            ik_flags: self.ik_flags,
            blend_in_ms: self.blend_in_ms,
            blend_out_ms: self.blend_out_ms,
            filter: self.filter,
            duration: self.duration,
            since: Instant::now(),
            resource,
        }
    }
}

/// The primitives of `api/animation.lua`, for resource `name`.
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "setPlayerAnimation",
        lua.create_function(
            move |_, (player, dictionary, clip, options): (i64, String, String, mlua::Table)| {
                let playing = Chosen::read(&options)?.playing(dictionary, clip, owner.clone());
                book(&book_of).play(player_id(player), playing);
                Ok(())
            },
        )?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "stopPlayerAnimation",
        lua.create_function(move |_, player: i64| {
            Ok(book(&book_of).stop_animation(player_id(player)))
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "playerAnimation",
        lua.create_function(move |_, player: i64| {
            Ok(book(&book_of).playing(player_id(player)).unzip())
        })?,
    )?;
    Ok(())
}
