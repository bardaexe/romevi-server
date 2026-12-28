// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! In-game functions as the server defines them, and what code in a game does with its page.

use crate::nui::dui::{Picture, Quad};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// An in-game function as the server defines it to a player's game: its source text (never
/// bytecode) and where it was written, so that an error names the server script's file and line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Function {
    /// The BLAKE3 hash of `file`, `line` and `source`: what a run names.
    pub hash: String,
    /// `function(...) ... end`, as written.
    pub source: String,
    /// The script it is in, as `resource/path`.
    pub file: String,
    /// The line its first word is on.
    pub line: u32,
    /// The globals of the resource's server scripts that hold it: other in-game functions of the
    /// resource call it by these names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
}

impl Function {
    /// The hash a function with this text, in this place, has.
    pub fn hash_of(file: &str, line: u32, source: &str) -> String {
        crate::resource::hash(format!("{file}\n{line}\n{source}").as_bytes())
    }
}

/// The keys and mouse buttons of one frame in a player's game, as Windows virtual keys (1, 2
/// and 4 are the mouse buttons), for in-game functions. Never on the wire. Empty while the game
/// is not in front, its menu is open, or a page has the keyboard. The frame's model screens
/// ([`ModelScreen`]) come with them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Keys {
    /// Held now.
    #[serde(default)]
    pub held: Vec<u32>,
    /// Went down since the frame before.
    #[serde(default)]
    pub pressed: Vec<u32>,
    /// Went up since the frame before.
    #[serde(default)]
    pub released: Vec<u32>,
    /// The game models' own screens of this frame.
    #[serde(default, skip_serializing_if = "ModelScreens::is_none")]
    pub screens: ModelScreens,
    /// The DUI that has the player's keyboard now (`dui:SetFocus`), if one has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<u32>,
}

/// The game models' own screens as in-game functions see them in one frame. Never on the wire.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelScreens {
    /// Whether this game can show DUIs on its models' screens (`dui:SetOnModelScreen`).
    #[serde(default)]
    pub supported: bool,
    /// The screens it has up now that a DUI is claimed for.
    #[serde(default)]
    pub up: Vec<ModelScreen>,
}

impl ModelScreens {
    /// Nothing to say: not supported, and none up.
    pub fn is_none(&self) -> bool {
        !self.supported && self.up.is_empty()
    }
}

/// A screen the game has up on an entity whose model a DUI is claimed for
/// (`dui:SetOnModelScreen`), as `dui:GetModelScreen` reads it. Never on the wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelScreen {
    /// The DUI claimed for the model.
    pub dui: u32,
    /// The entity, as natives take it (32 hex digits).
    pub entity: String,
    /// The entity's 64-bit model key.
    pub model: u64,
    /// Where the entity stands.
    pub position: [f32; 3],
    /// Whether the screen shows the DUI; false while the game's own picture is still there.
    pub shown: bool,
    /// Whether the player is using the screen now (a claim with `use`, shown).
    #[serde(default)]
    pub used: bool,
    /// The held actions that went down this frame, by the game's 32-bit ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presses: Vec<u32>,
}

/// What code running in a player's game (legacy client scripts, in-game functions) does with its
/// own resource's page, and its pages drawn into the world (DUIs, [`crate::nui::dui`]). Never on
/// the wire: the Lua runtime hands it to the framework.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Page {
    /// `SendNUIMessage(data)`.
    Message { resource: String, data: Value },
    /// `Nui.SetFocus(focus, cursor)`: the keyboard, the mouse or both; neither gives them back.
    Focus {
        resource: String,
        focus: bool,
        cursor: bool,
    },
    /// The answer to a page's callback that a handler in the game took.
    Reply { id: u64, status: u16, body: Value },
    /// `RegisterNUICallback(name, ...)` in the game: the page's calls to `name` are this game's
    /// to answer, not the server's.
    Callback { resource: String, name: String },
    /// The last run that answered `name` ended: the page's calls to it are the server's again.
    CallbackEnd { resource: String, name: String },
    /// The resource's code in this game is gone: its page's calls go to the server again, and
    /// its DUIs go.
    Release { resource: String },
    /// `Dui.Create(page, options)` in an in-game function: DUI `id` (this game's number for it)
    /// shows `page`, one of the resource's `dui_pages`.
    DuiCreate {
        id: u32,
        resource: String,
        page: String,
        picture: Picture,
    },
    /// `dui:AddQuad(name, options)`: the DUI is shown on this quad (the same name again moves it).
    DuiSurface { id: u32, name: String, quad: Quad },
    /// `dui:Send(data)`: a message to the DUI's page.
    DuiMessage { id: u32, data: Value },
    /// `dui:Delete()`, or the run that made it ended: the DUI goes.
    DuiDelete { id: u32 },
    /// `dui:SetOnPhone(on)`: the DUI is shown on the game phone's own screen from the next time
    /// the phone comes out (one DUI at a time), or the screen is the game's again.
    DuiPhone { id: u32, on: bool },
    /// `dui:SetPhoneApp(app)`: the stock app (ROME VI's word, `crate::phone::STOCK_APPS`) kept
    /// selected on the stock phone under the DUI on the phone's screen, or none.
    DuiPhoneApp { id: u32, app: Option<String> },
    /// `dui:OpenPhoneApp()`: the player's next launch opens the stock app kept under the DUI.
    DuiPhoneOpen { id: u32 },
    /// `dui:SetOnModelScreen(models, options)`: from the next time the game puts a screen on an
    /// entity of one of `models` (64-bit model keys; at its target `index`, any when none), the
    /// screen shows the DUI. No models: the screens are the game's again from the next time.
    /// `used`: the screen being up means the player uses the thing; then the game's actions in
    /// `hold` (32-bit ids) are the page's while it is.
    DuiModelScreen {
        id: u32,
        models: Vec<u64>,
        index: Option<u32>,
        #[serde(default)]
        used: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hold: Vec<u32>,
    },
    /// `dui:SetFocus(focus, cursor)`: the DUI's page is given the player's keyboard, and with
    /// `cursor` the mouse, which points at the page where it stands in the world; or gives them
    /// back.
    DuiFocus { id: u32, focus: bool, cursor: bool },
}
