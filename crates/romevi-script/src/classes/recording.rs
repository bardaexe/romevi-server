// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Recordings of players: `player:RecordVoice(options)`, `player:RecordScreen(options)` and
//! `recording:Stop()`
//! (`api/recording.lua`). The script asks here ([`primitives`]); the server begins the file,
//! orders the recording from the player's game, which asks the player when it must, and tells
//! the resource how it went through the internal hooks `romevi:recordStarted`,
//! `romevi:recordRefused` and `romevi:recordEnded`, then `Recording.OnEnded`. What is kept, and
//! how much may be, is the server's (`Recording.List`, the `recordings_*` settings).

use crate::runtime::{Outbound, Resource};
use mlua::Function;
use romevi_session::screen::Video;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// What `record` is called with: the player, the kind, the name, the reason, and a screen
/// recording's width, frames a second and bitrate (none for a voice recording).
type RecordArgs = (
    u64,
    String,
    String,
    String,
    Option<u32>,
    Option<u32>,
    Option<u32>,
);

/// The kinds a script may record, as `api/recording.lua` names them.
const KINDS: [&str; 2] = ["microphone", "screen"];

/// A screen recording's picture from the script's `width`, `fps` and `kbps`: none for another
/// kind; why not when one is outside its limits.
fn video_of(kind: &str, numbers: [Option<u32>; 3]) -> Result<Option<Video>, String> {
    if kind != "screen" {
        return Ok(None);
    }
    let defaults = Video::default();
    let video = Video {
        width: numbers[0].unwrap_or(defaults.width),
        fps: numbers[1].unwrap_or(defaults.fps),
        kbps: numbers[2].unwrap_or(defaults.kbps),
    };
    if !video.fits() {
        return Err("the picture's width, frames a second or bitrate is out of its limits".into());
    }
    Ok(Some(video))
}

/// The primitives of recordings: `record(player, kind, name, reason, width, fps, kbps)` asks for
/// recording `kind` of player `player` named `name` (empty: the server names it) with `reason`
/// shown to the player (a screen recording's picture as the last three); it gives the
/// recording's number, or nil and why it cannot ask. `recordStop(id)` asks the server to end it.
pub(crate) fn primitives(resource: &Resource, primitives: &mlua::Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let owner: String = primitives.get("name")?;
    let state = Arc::clone(&resource.state);
    let record = lua.create_function(
        move |_, (player, kind, name, reason, width, fps, kbps): RecordArgs| {
            if !KINDS.contains(&kind.as_str()) {
                return Ok((None, Some(format!("`{kind}` is not a kind of recording"))));
            }
            let video = match video_of(&kind, [width, fps, kbps]) {
                Ok(video) => video,
                Err(why) => return Ok((None, Some(why))),
            };
            let Some(reason) = romevi_session::capture::check_reason(&reason) else {
                return Ok((None, Some("the reason is too long".to_owned())));
            };
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if state.outgoing.len() >= crate::runtime::RESOURCE_QUEUE {
                return Ok((
                    None,
                    Some("too much waits to go out; ask less at once".into()),
                ));
            }
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            state.outgoing.push_back(Outbound::Record {
                player,
                id,
                resource: owner.clone(),
                name,
                reason,
                video,
            });
            Ok((Some(id), None))
        },
    )?;
    primitives.set("record", record)?;
    let owner: String = primitives.get("name")?;
    let state = Arc::clone(&resource.state);
    let stop: Function = lua.create_function(move |_, id: u64| {
        let mut state = state
            .lock()
            .map_err(|error| mlua::Error::runtime(error.to_string()))?;
        state.outgoing.push_back(Outbound::RecordStop {
            id,
            resource: owner.clone(),
        });
        Ok(())
    })?;
    primitives.set("recordStop", stop)
}

#[cfg(test)]
#[path = "recording/tests.rs"]
mod tests;
