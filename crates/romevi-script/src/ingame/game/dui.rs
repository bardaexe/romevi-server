// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pages drawn into the world from in-game functions (`ingame/dui.lua`): the DUIs of this game,
//! all resources together, their bounds, and the primitives that make, place, tell and delete
//! them. What they do goes out as [`Page`]'s `Dui*` words; the framework draws them.

use super::*;
use romevi_session::nui::{self, dui};
use std::collections::BTreeSet;

/// The DUIs the in-game functions of this game have now.
#[derive(Default)]
pub(super) struct Duis {
    /// The last number given; a DUI's number is never given again in this game.
    last: u32,
    live: BTreeMap<u32, Made>,
    /// The DUI on the game phone's own screen (`dui:SetOnPhone`), if one is.
    pub(super) on_phone: Option<u32>,
    /// The DUIs on game models' own screens (`dui:SetOnModelScreen`).
    pub(super) models: ModelClaims,
    /// The DUI that has the player's keyboard this frame, as the framework said.
    pub(super) focused: Option<u32>,
}

/// One DUI: whose it is, the run that made it, and what it holds.
struct Made {
    resource: String,
    task: u64,
    pixels: u64,
    surfaces: BTreeSet<String>,
    /// Why it cannot go on the phone's screen (its size), if it cannot.
    phone_problem: Option<String>,
}

impl Duis {
    /// A number for a new DUI of `resource`'s run `task`, or why it cannot have one.
    fn make(&mut self, resource: &str, task: u64, picture: &dui::Picture) -> Result<u32, String> {
        let of_run = self
            .live
            .values()
            .filter(|made| made.resource == resource && made.task == task)
            .count();
        if of_run >= dui::MAX_PER_RUN {
            return Err(format!(
                "a run has at most {} DUIs at once",
                dui::MAX_PER_RUN
            ));
        }
        if self.live.len() >= dui::MAX_IN_GAME {
            return Err(format!(
                "the in-game functions of a game have at most {} DUIs at once",
                dui::MAX_IN_GAME
            ));
        }
        let pixels: u64 = self.live.values().map(|made| made.pixels).sum();
        if pixels + picture.pixels() > dui::MAX_PIXELS {
            return Err(
                "the DUIs of this game would hold more pixels than two of 1920 x 1080: make \
                 them smaller or delete one"
                    .to_owned(),
            );
        }
        let id = self
            .last
            .checked_add(1)
            .ok_or("no DUI numbers are left in this game")?;
        self.last = id;
        self.live.insert(
            id,
            Made {
                resource: resource.to_owned(),
                task,
                pixels: picture.pixels(),
                surfaces: BTreeSet::new(),
                phone_problem: picture.phone_problem(),
            },
        );
        Ok(id)
    }

    /// Whether DUI `id` is `resource`'s and live.
    pub(super) fn is_owned(&self, resource: &str, id: u32) -> bool {
        self.live
            .get(&id)
            .is_some_and(|made| made.resource == resource)
    }

    /// DUI `id` when it is `resource`'s.
    fn owned(&mut self, resource: &str, id: u32) -> Option<&mut Made> {
        self.live
            .get_mut(&id)
            .filter(|made| made.resource == resource)
    }

    /// Delete `resource`'s DUI `id`; whether it was there.
    fn delete(&mut self, resource: &str, id: u32) -> bool {
        let deleted = self.owned(resource, id).is_some() && self.live.remove(&id).is_some();
        if deleted && self.on_phone == Some(id) {
            self.on_phone = None;
        }
        if deleted {
            self.models.forget(id);
        }
        deleted
    }

    /// `resource`'s DUI `id` on the phone's screen (`on`), or off it; why not. One DUI is on it
    /// at a time: another of the same resource is replaced, another resource's refuses.
    fn phone(&mut self, resource: &str, id: u32, on: bool) -> Result<(), String> {
        let made = self
            .owned(resource, id)
            .ok_or_else(|| "this DUI was deleted".to_owned())?;
        if !on {
            if self.on_phone == Some(id) {
                self.on_phone = None;
            }
            return Ok(());
        }
        if let Some(problem) = made.phone_problem.clone() {
            return Err(problem);
        }
        if self.models.has(id) {
            return Err("this DUI is on a model's screen (dui:SetOnModelScreen)".to_owned());
        }
        let other = self
            .on_phone
            .and_then(|shown| self.live.get(&shown))
            .is_some_and(|shown| shown.resource != resource);
        if other {
            return Err("the phone's screen shows another resource's page".to_owned());
        }
        self.on_phone = Some(id);
        Ok(())
    }

    /// Why `resource`'s DUI `id` cannot change what is under the phone's screen: it was deleted,
    /// or is not on the phone's screen.
    pub(super) fn holds_phone(&mut self, resource: &str, id: u32) -> Result<(), String> {
        self.owned(resource, id)
            .ok_or_else(|| "this DUI was deleted".to_owned())?;
        match self.on_phone == Some(id) {
            true => Ok(()),
            false => Err("this DUI is not on the phone's screen (dui:SetOnPhone(true))".to_owned()),
        }
    }

    /// Whether `resource`'s DUI `id` may be given the player's keyboard (`focus`) or give it back,
    /// or why not: it was deleted, or stands nowhere the mouse could point at.
    pub(super) fn may_focus(&mut self, resource: &str, id: u32, focus: bool) -> Result<(), String> {
        let made = self
            .owned(resource, id)
            .ok_or_else(|| "this DUI was deleted".to_owned())?;
        if focus && made.surfaces.is_empty() {
            return Err(
                "this DUI is on no surface of the world: put it on one with dui:AddQuad first (a \
                 page on the phone's or a model's screen cannot have the focus: read the keys \
                 with Key.WasPressed)"
                    .to_owned(),
            );
        }
        Ok(())
    }

    /// Run `task` of `resource` ended (or every run of it, with `None`): its DUIs go.
    pub(super) fn end(&mut self, resource: &str, task: Option<u64>) -> Vec<u32> {
        let gone: Vec<u32> = self
            .live
            .iter()
            .filter(|(_, made)| made.resource == resource && task.is_none_or(|t| made.task == t))
            .map(|(id, _)| *id)
            .collect();
        for id in &gone {
            self.live.remove(id);
            self.models.forget(*id);
        }
        if self.on_phone.is_some_and(|shown| gone.contains(&shown)) {
            self.on_phone = None;
        }
        gone
    }
}

/// Add `page` to what the resource says this frame, within [`MAX_PAGES`].
pub(super) fn say(shared: &Mutex<Shared>, page: Page) -> mlua::Result<()> {
    let mut shared = locked(shared)?;
    if shared.pages.len() >= MAX_PAGES {
        return Err(mlua::Error::runtime(
            "too much said to the pages at once: spread it over Thread.Wait(0)",
        ));
    }
    shared.pages.push(page);
    Ok(())
}

/// `duiCreate`, `duiQuad`, `duiSend`, `duiDelete` and `duiPhone` for resource `name`.
pub(super) fn install_dui(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    shared: &Arc<Mutex<Shared>>,
    duis: &Arc<Mutex<Duis>>,
    name: &str,
) -> mlua::Result<()> {
    let (out, registry, owner) = (Arc::clone(shared), Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiCreate",
        lua.create_function(
            move |_, (page, width, height, transparent, fps): (String, u32, u32, bool, u32)| {
                let fail = |why: String| mlua::Error::runtime(format!("Dui.Create: {why}"));
                let task = locked(&out)?.current.ok_or_else(|| {
                    mlua::Error::runtime("Dui.Create works inside an in-game function's run")
                })?;
                if page.contains("://") {
                    return Err(fail(
                        "a page drawn into the world is one of the resource's `dui_pages`".into(),
                    ));
                }
                nui::check_path(&page).map_err(|why| fail(why.to_string()))?;
                let picture = dui::Picture {
                    width,
                    height,
                    transparent,
                    fps,
                };
                if let Some(why) = picture.problem() {
                    return Err(fail(why));
                }
                let id = locked(&registry)?
                    .make(&owner, task, &picture)
                    .map_err(fail)?;
                say(
                    &out,
                    Page::DuiCreate {
                        id,
                        resource: owner.clone(),
                        page,
                        picture,
                    },
                )?;
                Ok(id)
            },
        )?,
    )?;
    install_quad(lua, primitives, shared, duis, name)?;
    install_send_and_delete(lua, primitives, shared, duis, name)
}

/// The numbers `duiQuad` takes after the DUI and the surface's name: position, rotation, size.
type QuadNumbers = (f32, f32, f32, f32, f32, f32, f32, f32);

fn install_quad(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    shared: &Arc<Mutex<Shared>>,
    duis: &Arc<Mutex<Duis>>,
    name: &str,
) -> mlua::Result<()> {
    let (out, registry, owner) = (Arc::clone(shared), Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiQuad",
        lua.create_function(
            move |_, (id, surface, numbers): (u32, String, QuadNumbers)| {
                let fail = |why: String| mlua::Error::runtime(format!("dui:AddQuad: {why}"));
                let (x, y, z, pitch, roll, heading, width, height) = numbers;
                let quad = dui::Quad {
                    position: [x, y, z],
                    rotation: [pitch, roll, heading],
                    width,
                    height,
                };
                if let Some(why) = dui::name_problem(&surface).or_else(|| quad.problem()) {
                    return Err(fail(why));
                }
                {
                    let mut duis = locked(&registry)?;
                    let made = duis
                        .owned(&owner, id)
                        .ok_or_else(|| fail("this DUI was deleted".into()))?;
                    if !made.surfaces.contains(&surface) && made.surfaces.len() >= dui::MAX_SURFACES
                    {
                        return Err(fail(format!(
                            "a DUI is shown on at most {} surfaces",
                            dui::MAX_SURFACES
                        )));
                    }
                    made.surfaces.insert(surface.clone());
                }
                say(
                    &out,
                    Page::DuiSurface {
                        id,
                        name: surface,
                        quad,
                    },
                )
            },
        )?,
    )
}

fn install_send_and_delete(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    shared: &Arc<Mutex<Shared>>,
    duis: &Arc<Mutex<Duis>>,
    name: &str,
) -> mlua::Result<()> {
    let (out, registry, owner) = (Arc::clone(shared), Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiSend",
        lua.create_function(move |lua, (id, data): (u32, Value)| {
            if locked(&registry)?.owned(&owner, id).is_none() {
                return Err(mlua::Error::runtime("dui:Send: this DUI was deleted"));
            }
            let data: serde_json::Value = crate::from_lua(lua, data)?;
            let size = serde_json::to_vec(&data).map_or(usize::MAX, |bytes| bytes.len());
            if size > packet::MAX_PACKET {
                return Err(mlua::Error::runtime(format!(
                    "dui:Send: at most {} KiB of data",
                    packet::MAX_PACKET / crate::KIB
                )));
            }
            say(&out, Page::DuiMessage { id, data })
        })?,
    )?;
    let (out, registry, owner) = (Arc::clone(shared), Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiDelete",
        lua.create_function(move |_, id: u32| {
            if !locked(&registry)?.delete(&owner, id) {
                return Ok(false);
            }
            say(&out, Page::DuiDelete { id })?;
            Ok(true)
        })?,
    )?;
    install_phone(lua, primitives, shared, duis, name)
}

fn install_phone(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    shared: &Arc<Mutex<Shared>>,
    duis: &Arc<Mutex<Duis>>,
    name: &str,
) -> mlua::Result<()> {
    let (out, registry, owner) = (Arc::clone(shared), Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiPhone",
        lua.create_function(move |_, (id, on): (u32, bool)| {
            locked(&registry)?
                .phone(&owner, id, on)
                .map_err(|why| mlua::Error::runtime(format!("dui:SetOnPhone: {why}")))?;
            say(&out, Page::DuiPhone { id, on })
        })?,
    )?;
    super::dui_phone::install(lua, primitives, shared, duis, name)?;
    super::dui_focus::install(lua, primitives, shared, duis, name)?;
    super::dui_model::install(lua, primitives, shared, duis, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> dui::Picture {
        dui::Picture {
            width,
            height,
            transparent: false,
            fps: dui::DEFAULT_FPS,
        }
    }

    #[test]
    fn duis_are_numbered_once_bounded_and_go_with_their_run() {
        let mut duis = Duis::default();
        let small = picture(512, 256);
        let ids: Vec<u32> = (0..dui::MAX_PER_RUN)
            .map(|_| duis.make("hud", 1, &small).unwrap())
            .collect();
        assert_eq!(ids, [1, 2, 3, 4]);
        assert!(duis.make("hud", 1, &small).unwrap_err().contains("a run"));
        // Another run, another resource: up to the game's bound.
        for _ in 0..dui::MAX_PER_RUN {
            duis.make("signs", 2, &small).unwrap();
        }
        assert!(duis.make("signs", 3, &small).unwrap_err().contains("game"));
        // Only its own resource deletes a DUI.
        assert!(!duis.delete("signs", 1));
        assert!(duis.delete("hud", 1));
        assert!(!duis.delete("hud", 1));
        // A number is never given twice.
        assert_eq!(duis.make("hud", 1, &small).unwrap(), 9);
        assert_eq!(duis.end("hud", Some(1)), [2, 3, 4, 9]);
        assert_eq!(duis.end("signs", None).len(), dui::MAX_PER_RUN);
        assert!(duis.live.is_empty());
        // The pixels of all of them: two full pictures at most.
        let full = picture(1920, 1080);
        duis.make("hud", 1, &full).unwrap();
        duis.make("hud", 2, &full).unwrap();
        assert!(duis.make("hud", 3, &small).unwrap_err().contains("pixels"));
    }

    #[test]
    fn one_dui_of_the_phone_s_size_is_on_the_phone_at_a_time() {
        let mut duis = Duis::default();
        let (width, height) = dui::PHONE_SCREEN;
        let screen = duis.make("phone", 1, &picture(width, height)).unwrap();
        let wide = duis.make("phone", 1, &picture(512, 256)).unwrap();
        let other = duis.make("bank", 2, &picture(width, height)).unwrap();
        assert!(
            duis.phone("phone", wide, true)
                .unwrap_err()
                .contains("512 by 1024")
        );
        assert!(
            duis.phone("bank", screen, true)
                .unwrap_err()
                .contains("deleted")
        );
        duis.phone("phone", screen, true).unwrap();
        assert_eq!(duis.on_phone, Some(screen));
        // Another resource waits until the screen is free.
        assert!(
            duis.phone("bank", other, true)
                .unwrap_err()
                .contains("another resource")
        );
        duis.phone("phone", screen, false).unwrap();
        duis.phone("bank", other, true).unwrap();
        assert_eq!(duis.on_phone, Some(other));
        // A DUI on the phone that goes frees the screen.
        assert_eq!(duis.end("bank", None), [other]);
        assert_eq!(duis.on_phone, None);
        duis.phone("phone", screen, true).unwrap();
        assert!(duis.delete("phone", screen));
        assert_eq!(duis.on_phone, None);
    }
}
