// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! DUIs on game models' own screens (`dui:SetOnModelScreen`, `dui:GetModelScreen`): which DUI
//! each model is claimed for, all resources together, and what the framework said is up this
//! frame. What goes out is [`Page::DuiModelScreen`]; the framework does the rest.

use super::*;
use mlua::IntoLuaMulti;
use romevi_session::nui::dui::{HOLD_MOST, MAX_MODEL_SCREENS, MODELS_PER_SCREEN};
use romevi_session::packet::{ModelScreen, ModelScreens};

/// The models each DUI on a model screen is claimed for, and the frame's screens.
#[derive(Default)]
pub(super) struct ModelClaims {
    /// By DUI: its resource and its models.
    by_dui: BTreeMap<u32, (String, Vec<u64>)>,
    /// What the framework said this frame.
    now: ModelScreens,
}

impl ModelClaims {
    /// Whether DUI `id` is claimed for a model.
    pub(super) fn has(&self, id: u32) -> bool {
        self.by_dui.contains_key(&id)
    }

    /// DUI `id` went: its models are free.
    pub(super) fn forget(&mut self, id: u32) {
        self.by_dui.remove(&id);
    }

    /// The framework's screens of a new frame.
    pub(super) fn frame(&mut self, now: ModelScreens) {
        self.now = now;
    }

    /// The screen DUI `id` is on now, if the game has one up.
    fn up(&self, id: u32) -> Option<&ModelScreen> {
        self.now.up.iter().find(|screen| screen.dui == id)
    }

    /// `resource`'s DUI `id` claimed for `models` (none: let go), or why not. A model another of
    /// the resource's DUIs had moves to this one; another resource's model refuses.
    fn claim(&mut self, resource: &str, id: u32, models: Vec<u64>) -> Result<(), String> {
        if models.is_empty() {
            self.forget(id);
            return Ok(());
        }
        if models.len() > MODELS_PER_SCREEN {
            return Err(format!(
                "at most {MODELS_PER_SCREEN} models, not {}",
                models.len()
            ));
        }
        let taken = self.by_dui.iter().find(|(other, (owner, held))| {
            **other != id && owner != resource && held.iter().any(|model| models.contains(model))
        });
        if let Some((_, (owner, _))) = taken {
            return Err(format!(
                "one of these models is on a screen of resource {owner}'s"
            ));
        }
        if !self.has(id) && self.by_dui.len() >= MAX_MODEL_SCREENS {
            return Err(format!(
                "a game has at most {MAX_MODEL_SCREENS} DUIs on models' screens at once"
            ));
        }
        for (_, held) in self.by_dui.values_mut() {
            held.retain(|model| !models.contains(model));
        }
        self.by_dui.retain(|_, (_, held)| !held.is_empty());
        self.by_dui.insert(id, (resource.to_owned(), models));
        Ok(())
    }
}

impl Duis {
    /// `resource`'s DUI `id` on the screens of `models`, or off them; whether this game can show
    /// it at all, or why it may not be.
    fn model_screen(&mut self, resource: &str, id: u32, models: Vec<u64>) -> Result<bool, String> {
        if !self.is_owned(resource, id) {
            return Err("this DUI was deleted".to_owned());
        }
        if models.is_empty() {
            self.models.forget(id);
            return Ok(self.models.now.supported);
        }
        if self.on_phone == Some(id) {
            return Err("this DUI is on the phone's screen (dui:SetOnPhone)".to_owned());
        }
        if !self.models.now.supported {
            return Ok(false);
        }
        self.models.claim(resource, id, models)?;
        Ok(true)
    }
}

/// What `duiModelScreenNow` gives: the entity, its model as `0x` and 16 hex digits, where it
/// stands, whether the screen shows the DUI, and whether the player uses it.
type Up = (String, String, f32, f32, f32, bool, bool);

/// What `duiModelScreen` takes after the DUI: the models, the index, `use` and `hold`.
type Claimed = (Vec<i64>, Option<u32>, bool, Vec<i64>);

/// Why `hold` cannot be held for a claim with `used`, or nothing.
fn hold_problem(used: bool, hold: &[i64]) -> Option<String> {
    if !used && !hold.is_empty() {
        return Some("options.hold needs options.use".to_owned());
    }
    (hold.len() > HOLD_MOST)
        .then(|| format!("at most {HOLD_MOST} actions are held, not {}", hold.len()))
}

/// `duiModelScreen(id, models, index, used, hold)`, `duiModelScreenNow(id)` and
/// `duiActionPressed(id, action)` for resource `name`.
pub(super) fn install(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    shared: &Arc<Mutex<Shared>>,
    duis: &Arc<Mutex<Duis>>,
    name: &str,
) -> mlua::Result<()> {
    let (out, registry, owner) = (Arc::clone(shared), Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiModelScreen",
        lua.create_function(
            move |_, (id, (models, index, used, hold)): (u32, Claimed)| {
                let refused =
                    |why: String| mlua::Error::runtime(format!("dui:SetOnModelScreen: {why}"));
                if let Some(why) = hold_problem(used, &hold) {
                    return Err(refused(why));
                }
                let models: Vec<u64> = models.into_iter().map(|model| model as u64).collect();
                let works = locked(&registry)?
                    .model_screen(&owner, id, models.clone())
                    .map_err(refused)?;
                if works {
                    let hold = hold.into_iter().map(|action| action as u32).collect();
                    let page = Page::DuiModelScreen {
                        id,
                        models,
                        index,
                        used,
                        hold,
                    };
                    say(&out, page)?;
                }
                Ok(works)
            },
        )?,
    )?;
    let (registry, owner) = (Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiModelScreenNow",
        lua.create_function(move |lua, id: u32| {
            let duis = locked(&registry)?;
            if !duis.is_owned(&owner, id) {
                return Err(mlua::Error::runtime(
                    "dui:GetModelScreen: this DUI was deleted",
                ));
            }
            let Some(screen) = duis.models.up(id) else {
                return Ok(MultiValue::new());
            };
            let [x, y, z] = screen.position;
            let up: Up = (
                screen.entity.clone(),
                format!("0x{:016x}", screen.model),
                x,
                y,
                z,
                screen.shown,
                screen.used,
            );
            up.into_lua_multi(lua)
        })?,
    )?;
    install_pressed(lua, primitives, duis, name)
}

/// `duiActionPressed(id, action)` for resource `name`.
fn install_pressed(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    duis: &Arc<Mutex<Duis>>,
    name: &str,
) -> mlua::Result<()> {
    let (registry, owner) = (Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiActionPressed",
        lua.create_function(move |_, (id, action): (u32, i64)| {
            let duis = locked(&registry)?;
            if !duis.is_owned(&owner, id) {
                return Err(mlua::Error::runtime(
                    "dui:WasActionPressed: this DUI was deleted",
                ));
            }
            Ok(duis
                .models
                .up(id)
                .is_some_and(|screen| screen.presses.contains(&(action as u32))))
        })?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BANK: u64 = 0x1111_2222_3333_4444;
    const TV: u64 = 0x0000_0000_0000_0B0B;

    #[test]
    fn a_model_is_one_dui_s_and_a_game_has_few_of_them() {
        let mut claims = ModelClaims::default();
        claims.claim("bank", 1, vec![BANK]).unwrap();
        assert!(
            claims
                .claim("shop", 2, vec![TV, BANK])
                .unwrap_err()
                .contains("bank")
        );
        // Another DUI of the same resource takes the model over.
        claims.claim("bank", 3, vec![BANK]).unwrap();
        assert!(!claims.has(1) && claims.has(3));
        claims.claim("shop", 2, vec![TV]).unwrap();
        for id in 4..=5 {
            claims.claim("shop", id, vec![id.into()]).unwrap();
        }
        assert!(
            claims
                .claim("shop", 6, vec![6])
                .unwrap_err()
                .contains("at most")
        );
        assert!(
            claims
                .claim("shop", 2, (0..=MODELS_PER_SCREEN as u64).collect())
                .unwrap_err()
                .contains("models")
        );
        // Letting go frees the place.
        claims.claim("shop", 5, vec![]).unwrap();
        claims.claim("shop", 6, vec![6]).unwrap();
        claims.forget(6);
        assert!(!claims.has(6));
    }

    #[test]
    fn actions_are_held_only_for_a_used_screen_and_a_few_at_once() {
        assert_eq!(hold_problem(false, &[]), None);
        assert_eq!(hold_problem(true, &[1, 2]), None);
        assert!(hold_problem(false, &[1]).unwrap().contains("use"));
        let many: Vec<i64> = (0..=HOLD_MOST as i64).collect();
        assert!(hold_problem(true, &many).unwrap().contains("at most"));
        // An action's name hashes as the game's control table names it (`INPUT_PHONE`, as the
        // framework's own game systems hold it).
        assert_eq!(romevi_natives::joaat("INPUT_PHONE"), 0x4CF8_71D0);
    }

    #[test]
    fn the_frame_s_screens_are_found_by_dui() {
        let mut claims = ModelClaims::default();
        let screen = ModelScreen {
            dui: 2,
            entity: "00000000000000000000000000000A01".into(),
            model: BANK,
            position: [1.0, 2.0, 3.0],
            shown: true,
            used: false,
            presses: Vec::new(),
        };
        claims.frame(ModelScreens {
            supported: true,
            up: vec![screen.clone()],
        });
        assert_eq!(claims.up(2), Some(&screen));
        assert_eq!(claims.up(1), None);
    }
}
