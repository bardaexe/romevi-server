// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Photos of a player's game: `player:TakePhoto(options)` (`api/photo.lua`), a promise of the
//! game's frame as a PNG, only of a player who shares `screenshots` with this server.
//!
//! `api/photo.lua` asks the player's decision first, as `player:GetProfile('screenshots')`
//! does, every time; only once it is shared does it ask the game here ([`primitives`]). The
//! server orders the photo (`romevi_session::photo`), puts its parts together and hands it to
//! [`Runtime::photo_result`]. A photo the game does not send within [`PATIENCE`] fails.

use crate::runtime::{Outbound, Resource, Runtime};
use mlua::{Function, Value};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// How long the game has to send a photo.
pub(crate) const PATIENCE: Duration = Duration::from_secs(30);
/// The most photos one resource waits on at a time.
const WAITING: usize = 16;
/// What a photo that came too late fails with.
const TOO_LATE: &str = "the player's game did not send the photo in time";

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A photo a script waits on.
pub(crate) struct Waiting {
    pub player: u64,
    pub handler: Function,
    pub due: Duration,
}

/// A photo as the server put it together: its size and its PNG.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}

/// The primitive of `player:TakePhoto` (`api/photo.lua`): `photo(player, width, handler)` asks
/// player `player`'s game for a photo at most `width` wide (64 to 1280). `handler` gets
/// `(true, width, height, png)`, or `(false, why)`. Returns why it cannot ask, or nothing.
pub(crate) fn primitives(resource: &Resource, primitives: &mlua::Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let owner: String = primitives.get("name")?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "photo",
        lua.create_function(move |_, (player, width, handler): (u64, u32, Function)| {
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if state.photos.len() >= WAITING {
                return Ok(Some(format!(
                    "a resource waits for at most {WAITING} photos at once"
                )));
            }
            if state.outgoing.len() >= crate::runtime::RESOURCE_QUEUE {
                return Ok(Some(
                    "too much waits to go out; ask less at once".to_owned(),
                ));
            }
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let due = state.now.saturating_add(PATIENCE);
            state.photos.insert(
                id,
                Waiting {
                    player,
                    handler,
                    due,
                },
            );
            state.outgoing.push_back(Outbound::Photo {
                player,
                id,
                width: romevi_session::photo::width_of(Some(width)),
                resource: owner.clone(),
            });
            Ok(None)
        })?,
    )
}

impl Runtime {
    /// Photo `id` of `player`'s game: taken, or why not. Returns whether a script was waiting
    /// for it (a photo nobody asked for, or of another player, reaches nobody).
    pub fn photo_result(&mut self, player: u64, id: u64, photo: Result<Taken, String>) -> bool {
        let found = self.resources.iter().find_map(|(name, resource)| {
            let mut state = resource.state.lock().ok()?;
            if state.photos.get(&id)?.player != player {
                return None;
            }
            state
                .photos
                .remove(&id)
                .map(|waiting| (name.clone(), waiting))
        });
        let Some((name, waiting)) = found else {
            return false;
        };
        self.answer_photo(&name, waiting, photo);
        true
    }

    /// The photos the games did not send in time fail.
    pub(crate) fn expire_photos(&mut self, now: Duration) {
        let mut late = Vec::new();
        for (name, resource) in &self.resources {
            let Ok(mut state) = resource.state.lock() else {
                continue;
            };
            let ids: Vec<u64> = state
                .photos
                .iter()
                .filter(|(_, waiting)| waiting.due <= now)
                .map(|(id, _)| *id)
                .collect();
            for id in ids {
                if let Some(waiting) = state.photos.remove(&id) {
                    late.push((name.clone(), waiting));
                }
            }
        }
        for (name, waiting) in late {
            self.answer_photo(&name, waiting, Err(TOO_LATE.to_owned()));
        }
    }

    fn answer_photo(&mut self, name: &str, waiting: Waiting, photo: Result<Taken, String>) {
        let Some(resource) = self.resources.get(name) else {
            return;
        };
        let lua = &resource.vm.lua;
        let result = (|| {
            let args = match photo {
                Ok(taken) => vec![
                    Value::Boolean(true),
                    Value::Integer(i64::from(taken.width)),
                    Value::Integer(i64::from(taken.height)),
                    Value::String(lua.create_string(&taken.png)?),
                ],
                Err(why) => vec![
                    Value::Boolean(false),
                    Value::String(lua.create_string(why)?),
                ],
            };
            let thread = lua.create_thread(waiting.handler)?;
            resource
                .vm
                .resume(&thread, mlua::MultiValue::from_vec(args))?;
            Ok::<(), mlua::Error>(())
        })();
        if let Err(error) = result {
            self.record(crate::failure::in_handler(name, "player:TakePhoto", &error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Taken;
    use crate::{Outbound, Runtime};
    use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
    use serde_json::json;
    use std::{collections::BTreeMap, time::Duration};

    fn started(script: &str) -> Runtime {
        let files = BTreeMap::from([
            ("manifest.lua".to_owned(), b"script 'main.lua'".to_vec()),
            ("main.lua".to_owned(), script.as_bytes().to_vec()),
        ]);
        let bundle = CachedResource {
            info: ResourceInfo {
                name: "photos".into(),
                version_hash: version_hash(&files),
            },
            files,
        };
        let mut runtime = Runtime::new();
        runtime.start(&bundle).unwrap();
        runtime.set_players(&[crate::ScriptPlayer {
            id: 3,
            name: "p3".into(),
            identifier: None,
            coords: None,
            dead: None,
            admin: false,
            account: None,
            health: None,
        }]);
        runtime
    }

    const SCRIPT: &str = r#"
        Command.Register('go', function()
            local ok, photo = pcall(function() return Player.Get(3):TakePhoto(320):Await() end)
            if ok then
                print(('%d|%d|%s'):format(photo.width, photo.height, photo.png))
            else
                print('no: ' .. tostring(photo))
            end
        end)
    "#;

    /// The profile calls (id, fields) and photo calls (id, width) the runtime sent, and what
    /// the scripts printed.
    #[allow(clippy::type_complexity)]
    fn drained(runtime: &mut Runtime) -> (Vec<(u64, Vec<String>)>, Vec<(u64, u32)>, Vec<String>) {
        let (mut asked, mut photos, mut printed) = (Vec::new(), Vec::new(), Vec::new());
        for out in runtime.drain() {
            match out {
                Outbound::Profile { id, fields, .. } => asked.push((id, fields)),
                Outbound::Photo { id, width, .. } => photos.push((id, width)),
                Outbound::Log { message, .. } => printed.push(message),
                _ => {}
            }
        }
        (asked, photos, printed)
    }

    fn tick(runtime: &mut Runtime, at: Duration) {
        runtime.tick(at, Duration::from_millis(5));
    }

    #[test]
    fn a_photo_is_asked_of_the_game_only_once_the_player_shares_screenshots() {
        let mut runtime = started(SCRIPT);
        runtime.command(0, "go", true).unwrap();
        let (asked, photos, _) = drained(&mut runtime);
        assert_eq!(asked[0].1, ["screenshots"]);
        assert!(photos.is_empty(), "not before the player's decision");
        let shared = json!({ "screenshots": "" });
        assert!(runtime.profile_result(3, asked[0].0, shared.as_object().unwrap()));
        tick(&mut runtime, Duration::from_millis(10));
        let (_, photos, _) = drained(&mut runtime);
        assert_eq!(photos.len(), 1);
        let (id, width) = photos[0];
        assert_eq!(width, 320);
        let taken = Taken {
            width: 320,
            height: 180,
            png: b"PNG".to_vec(),
        };
        assert!(
            !runtime.photo_result(4, id, Ok(taken.clone())),
            "another player's"
        );
        assert!(runtime.photo_result(3, id, Ok(taken.clone())));
        tick(&mut runtime, Duration::from_millis(20));
        assert_eq!(drained(&mut runtime).2, ["320|180|PNG"]);
        assert!(!runtime.photo_result(3, id, Ok(taken)), "taken once");
    }

    #[test]
    fn a_refusal_or_a_game_that_never_sends_rejects() {
        let mut runtime = started(SCRIPT);
        runtime.command(0, "go", true).unwrap();
        let (asked, _, _) = drained(&mut runtime);
        assert!(runtime.profile_result(3, asked[0].0, &serde_json::Map::new()));
        tick(&mut runtime, Duration::from_millis(10));
        let (_, photos, printed) = drained(&mut runtime);
        assert!(photos.is_empty());
        assert_eq!(
            printed,
            ["no: the player does not share screenshots with this server"]
        );
        runtime.command(0, "go", true).unwrap();
        let (asked, _, _) = drained(&mut runtime);
        let shared = json!({ "screenshots": "" });
        runtime.profile_result(3, asked[0].0, shared.as_object().unwrap());
        tick(&mut runtime, Duration::from_millis(20));
        drained(&mut runtime);
        tick(&mut runtime, super::PATIENCE + Duration::from_secs(1));
        tick(&mut runtime, super::PATIENCE + Duration::from_secs(2));
        assert_eq!(
            drained(&mut runtime).2,
            [format!("no: {}", super::TOO_LATE)]
        );
    }
}
