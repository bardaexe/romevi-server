// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What leaves the runtime for the server: the outgoing queue, fight rules and the game's calls.

use super::*;

/// A page's call answered: HTTP's "OK".
pub(crate) const STATUS_OK: u16 = 200;
/// A page's call that nothing takes: HTTP's "not found".
pub(crate) const STATUS_NOT_FOUND: u16 = 404;
/// A page's call past the rate its resource set (`Nui.SetCallbackLimit`).
pub(crate) const STATUS_LIMITED: u16 = 429;
/// The HTTP status a page is answered with when its call carries more than the resource takes.
pub(crate) const STATUS_TOO_LARGE: u16 = 413;
/// A page's call whose handler failed: HTTP's "internal server error".
pub(crate) const STATUS_FAILED: u16 = 500;

/// What a resource sets for fights between players; the server's referee applies it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum FightRule {
    /// A weapon's damage in points of a 100-point bar; none: the server's table again.
    WeaponDamage { weapon: u32, damage: Option<f32> },
    /// How far a weapon's shots are heard, in metres (and so shown through cover); none: the
    /// server's own range.
    WeaponLoudness { weapon: u32, metres: Option<f32> },
    /// Whether players on the same team hurt each other (on by default).
    FriendlyFire { enabled: bool },
    /// The player's team; none: no team.
    Team { player: u64, team: Option<String> },
    /// The player holds `weapon` as a weapon a resource defined (`Weapon.Define`); none: as the
    /// game's own (or nothing defined).
    Variant {
        player: u64,
        weapon: u32,
        variant: Option<WeaponVariant>,
    },
    /// Whether hits with a weapon count; none: with every weapon, each one's own word forgotten.
    WeaponAllowed { weapon: Option<u32>, allowed: bool },
    /// The shots a second a weapon fires at most; none: the server's own limit.
    WeaponFireRate {
        weapon: u32,
        per_second: Option<f32>,
    },
    /// How far a hit with a weapon counts, in metres; none: the server's own limit.
    WeaponRange { weapon: u32, metres: Option<f32> },
    /// The server gave the player the weapon (`player:GiveWeapon`), or gives it no longer.
    Given { player: u64, weapon: u32, on: bool },
}

/// A weapon a resource defined, as the referee takes it for the player who holds it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WeaponVariant {
    pub name: String,
    /// Points of a 100-point bar a hit takes; none: the base weapon's.
    pub damage: Option<f32>,
    /// The farthest a hit counts, in metres; none: the referee's own range.
    pub range: Option<f32>,
    /// What a hit on the head is multiplied by.
    pub headshot: f32,
}

/// What the runtime hands the server ([`Runtime::drain`]).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "direction", rename_all = "snake_case")]
pub enum Outbound {
    /// A line for the server's console: a script's `print`, a warning at start.
    Log { resource: String, message: String },
    /// A debug line: something that went wrong for a resource without being its script's error.
    Debug { resource: String, message: String },
    /// Remove the player from the server.
    Drop { player: u64, reason: String },
    /// Move the player; turned `heading` (radians) when given, else as they face.
    Teleport {
        player: u64,
        coords: [f32; 3],
        #[serde(default)]
        heading: Option<f32>,
    },
    /// Put the player in the world; the server shows them once their game confirms.
    Spawn {
        player: u64,
        position: [f32; 3],
        heading: f32,
    },
    /// Take the player out of the world until spawned again.
    Despawn { player: u64 },
    /// A rule for fights between players; the resource's rules go when it stops.
    Fight { resource: String, rule: FightRule },
    /// `Command.Run`: run as `resource.<name>` if its ACEs allow; with a player, as that player.
    Command {
        resource: String,
        line: String,
        player: Option<u64>,
    },
    /// A command handler's answer; player 0 is the console.
    Reply {
        resource: String,
        player: u64,
        text: String,
    },
    /// `Nui.Send` to the resource's page in a player's game (-1: everyone).
    NuiMessage {
        target: i64,
        resource: String,
        data: serde_json::Value,
    },
    /// `Nui.SetFocus`.
    NuiFocus {
        target: i64,
        resource: String,
        focus: bool,
        cursor: bool,
    },
    /// Run a native in a player's game (-1: everyone); `id` 0 wants no answer.
    Native {
        target: i64,
        id: u64,
        hash: u64,
        args: Vec<serde_json::Value>,
        resource: String,
    },
    /// A rule or order for explosions, projectiles and fire.
    Blast {
        resource: String,
        blast: crate::blasts::Blast,
    },
    /// What a `Nui.OnCallback` handler answered the page with.
    NuiReply {
        /// The resource whose page called.
        resource: String,
        player: u64,
        id: u64,
        status: u16,
        body: serde_json::Value,
    },
    /// Give a player's game an in-game function of the resource.
    Define {
        target: u64,
        resource: String,
        function: romevi_session::packet::Function,
        /// The resource is in Pluto's compatible mode (its manifest's `compatible_mode = true`).
        compatible: bool,
    },
    /// The resource stopped: every game forgets its in-game functions and runs.
    Forget { resource: String },
    /// Run an in-game function (its hash, or a built-in name) in a player's game.
    Run {
        player: u64,
        resource: String,
        task: u64,
        function: String,
        args: Vec<serde_json::Value>,
    },
    /// `task:Send(data)`.
    Send {
        player: u64,
        resource: String,
        task: u64,
        data: serde_json::Value,
    },
    /// `task:Cancel()`.
    Cancel {
        player: u64,
        resource: String,
        task: u64,
    },
    /// `player:GetProfile`: ask the portal; [`Runtime::profile_result`] takes the answer.
    Profile {
        player: u64,
        id: u64,
        fields: Vec<String>,
        resource: String,
    },
    /// `player:TakePhoto`: ask their game for a photo at most `width` wide, from `camera` when
    /// there is one; [`Runtime::photo_result`] takes it.
    Photo {
        player: u64,
        id: u64,
        width: u32,
        camera: Option<romevi_session::photo::Camera>,
        resource: String,
    },
    /// `player:RecordVoice` and `player:RecordScreen`: record player `player`'s microphone (no `video`)
    /// or their game (its picture) as recording `id` of `resource`, named `name` (empty: the server names
    /// it).
    Record {
        player: u64,
        id: u64,
        resource: String,
        name: String,
        video: Option<romevi_session::screen::Video>,
        /// Whether a recording of the game has its sound.
        sound: bool,
    },
    /// `recording:Stop`: end recording `id` of `resource`.
    RecordStop { id: u64, resource: String },
}

/// The game an in-game function runs in.
pub trait Game: Send + Sync {
    /// Run the native registered as `hash`, with arguments in the wire form of
    /// `romevi_natives`, for a script of `resource`: its results, or why not.
    fn invoke(
        &self,
        resource: &str,
        hash: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String>;

    /// How this game plays one other player's voice (`Voice.SetLocalMuted` and its kin in an
    /// in-game function of `resource`): call `which` of the game's voice with `args`, its
    /// results or why not. A game without voice refuses.
    fn voice(
        &self,
        resource: &str,
        which: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        let _ = (resource, which, args);
        Err("this game has no voice".to_owned())
    }

    /// The game's text on the screen (`ScreenText` in an in-game function of `resource`): call
    /// `which` of the game's screen text with `args`, its results or why not. A game that draws
    /// no text refuses.
    fn screen_text(
        &self,
        resource: &str,
        which: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        let _ = (resource, which, args);
        Err("this game draws no text on the screen".to_owned())
    }

    /// A game movie's call (the in-game `Gfx` of `resource`): `which` of
    /// `romevi_session::gfx::calls`, with `args`; its answer or why not. A game that draws no
    /// game movies refuses.
    fn gfx(
        &self,
        resource: &str,
        which: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        let _ = (resource, which, args);
        Err("this game draws no game movies".to_owned())
    }

    /// The map's own props near a place (`MapProp.FindNear` in an in-game function of
    /// `resource`): `args` are the place's x, y and z, the radius and the list of model keys;
    /// the answer is one object per prop (`model`, `position`, `rotation` or null, `distance`),
    /// nearest first, or why not. A game without it refuses.
    fn map_props(
        &self,
        resource: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        let _ = (resource, args);
        Err("this game cannot look for the map's props".to_owned())
    }

    /// A car's gears this frame (`Drivetrain.Read` in an in-game function of
    /// `resource`): `args` is the vehicle's handle; the answer is one object (`gear`, `nextGear`,
    /// `gears`) or null when the game cannot read that vehicle, or why not. A game
    /// without it answers null.
    fn drivetrain(
        &self,
        resource: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        let _ = (resource, args);
        Ok(vec![serde_json::Value::Null])
    }
}

impl Runtime {
    /// Everything queued for the server: the runtime's own queue first, then each running
    /// resource's, in name order. A new list each call; a host that drains every turn keeps a
    /// buffer for [`Runtime::drain_into`] instead.
    pub fn drain(&mut self) -> Vec<Outbound> {
        let mut out = Vec::new();
        self.drain_into(&mut out);
        out
    }

    /// [`Runtime::drain`] appended to `out`, the caller's buffer: once it has grown to a turn's
    /// output, turns of that size need no new memory for it.
    pub fn drain_into(&mut self, out: &mut Vec<Outbound>) {
        out.extend(self.outgoing.drain(..));
        for resource in self.resources.values() {
            if let Ok(mut state) = resource.state.lock() {
                out.extend(state.outgoing.drain(..));
            }
        }
    }

    /// One error line for the server. A waiting thread that ended quietly (its player left, or
    /// its resource is stopping) is no error: a debug line says so.
    pub(crate) fn record(&mut self, error: String) {
        if let Some((_, after)) = error.split_once(crate::failure::QUIET) {
            let resource = error.split('/').next().unwrap_or_default().to_owned();
            let message = after.lines().next().unwrap_or_default();
            if self.outgoing.len() < QUEUE {
                self.outgoing.push_back(Outbound::Debug {
                    resource,
                    message: format!("a waiting thread ended: {message}"),
                });
            }
            return;
        }
        if self.errors.len() >= ERRORS {
            self.errors.pop_front();
        }
        self.errors.push_back(error);
    }
}
