// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The packets from the server to a player's game.

use super::codec::{decode, encode};
use super::page::Function;
use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// From the server to a player's game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ToClient {
    /// `SendNUIMessage`: hand `data` to the resource's page as a `message` event.
    #[serde(rename = "nui.message")]
    NuiMessage { resource: String, data: Value },
    /// `Nui.SetFocus`: whether the resource's page has the keyboard (and the game does not),
    /// and whether it has the mouse, with a cursor. The mouse alone (`focus: false, cursor:
    /// true`) leaves the keyboard to the game; neither gives them back.
    #[serde(rename = "nui.focus")]
    NuiFocus {
        resource: String,
        focus: bool,
        cursor: bool,
    },
    /// The answer to a page's callback (`fetch('https://<resource>/<name>')`).
    #[serde(rename = "nui.reply")]
    NuiReply { id: u64, status: u16, body: Value },
    /// Run a game native in this player's game. `id` 0: no result is wanted. `resource` is
    /// the resource whose script asked, for the game's errors and log.
    #[serde(rename = "native")]
    Native {
        id: u64,
        name: String,
        args: Vec<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resource: Option<String>,
    },
    /// An in-game function of the resource (sent at join, and when the resource starts).
    /// `compatible`: the resource is in Pluto's compatible mode, and so is its text.
    #[serde(rename = "fn.define")]
    Define {
        resource: String,
        function: Function,
        #[serde(default)]
        compatible: bool,
    },
    /// The resource stopped: its in-game functions, and their runs, are gone.
    #[serde(rename = "fn.forget")]
    Forget { resource: String },
    /// Run an in-game function: one of the resource's by its hash, or one of the framework's
    /// (`romevi:preload`, `romevi:keys`, `romevi:controls`). `task` names the run.
    #[serde(rename = "fn.run")]
    Run {
        resource: String,
        task: u64,
        function: String,
        args: Vec<Value>,
    },
    /// New data for a running function (`task:send(data)`).
    #[serde(rename = "fn.send")]
    Send {
        resource: String,
        task: u64,
        data: Value,
    },
    /// Stop a run (`task:cancel()`); nothing is answered.
    #[serde(rename = "fn.cancel")]
    Cancel { resource: String, task: u64 },
    /// The interactions this player's game shows (`Interaction`, [`crate::gameui`]): those to add
    /// or change, and the ids to take away. At most [`crate::gameui::MAX_SENT_INTERACTIONS`] at once.
    #[serde(rename = "ui.interactions")]
    UiInteractions {
        #[serde(default)]
        set: Vec<crate::gameui::Interaction>,
        #[serde(default)]
        remove: Vec<u32>,
        /// The options of those in `set` that have several, which the game shows itself, with a
        /// button each. A game that does not know this field ignores it and shows the one prompt
        /// in `set`, whose use opens the server's list of them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<crate::gameui::Offers>,
    },
    /// Open a menu (`menu:Open`); one open before is replaced.
    #[serde(rename = "ui.menu")]
    UiMenu(crate::gameui::Menu),
    /// The open menu's rows changed: all of them, for a new serial (the old one's reports are
    /// void). The game keeps the highlighted row where it can.
    #[serde(rename = "ui.menu.rows")]
    UiMenuRows {
        serial: u32,
        before: u32,
        rows: Vec<crate::gameui::Row>,
    },
    /// Close the menu of this opening.
    #[serde(rename = "ui.menu.close")]
    UiMenuClose { serial: u32 },
    /// Ask the player (`Dialog.Ask`): one dialog at a time; a new one replaces it.
    #[serde(rename = "ui.dialog")]
    UiDialog {
        id: u32,
        title: String,
        text: String,
        choices: Vec<String>,
    },
    /// Take this dialog down.
    #[serde(rename = "ui.dialog.close")]
    UiDialogClose { id: u32 },
    /// Show a notice (`player:Notify`): its kind (one of [`crate::gameui::NOTICE_KINDS`]), title,
    /// text and how long, in ms (the kind's own when none).
    #[serde(rename = "ui.notice")]
    UiNotice {
        kind: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        title: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ms: Option<u32>,
    },
    /// Take down the notices showing, of one kind or all.
    #[serde(rename = "ui.notice.clear")]
    UiNoticeClear {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
    },
    /// An order of the server's ([`crate::order`]): its name (`order`) and its fields.
    #[serde(rename = "order")]
    Order(crate::Order),
    /// The objective line (`player:SetObjective`); none clears it.
    #[serde(rename = "ui.objective")]
    UiObjective {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// The resources' entries in the pause menu that this player sees, and what resources changed
    /// of the game's own: whole, each time either changes ([`crate::gameui::pause`]).
    #[serde(rename = "ui.pause.entries")]
    UiPauseEntries {
        entries: Vec<crate::gameui::pause::Entry>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        game: Vec<crate::gameui::pause::GameEntry>,
    },
    /// A page of the pause menu as this player sees it, whole, with a new serial each time (the
    /// old one's reports are void).
    #[serde(rename = "ui.pause.page")]
    UiPausePage(crate::gameui::pause::Page),
    /// The page is gone.
    #[serde(rename = "ui.pause.forget")]
    UiPauseForget { page: u32 },
    /// Open the pause menu on this page (`page:Open`).
    #[serde(rename = "ui.pause.open")]
    UiPauseOpen { page: u32, serial: u32 },
    /// Leave this page if it is open (`page:Close`).
    #[serde(rename = "ui.pause.close")]
    UiPauseClose { page: u32 },
    /// The characters of the player's switcher, whole, each time one changes; none: it does not
    /// open ([`crate::gameui::switcher`], like the next two only to a game that answered).
    #[serde(rename = "ui.switcher")]
    UiSwitcher {
        entries: Vec<crate::gameui::switcher::Entry>,
        /// More of them come in the next one of these.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        more: bool,
    },
    /// What the switcher shows, and how many tiles.
    #[serde(rename = "ui.switcher.options")]
    UiSwitcherOptions(crate::gameui::switcher::Options),
    /// The highlight goes to this character: now, or once the switcher comes up.
    #[serde(rename = "ui.switcher.select")]
    UiSwitcherSelect { key: u32 },
    /// Show the switcher (`switcher:Open`), or take it down.
    #[serde(rename = "ui.switcher.show")]
    UiSwitcherShow { open: bool },
    /// A picture an entry shows instead of a portrait, once a connection, before the entry.
    #[serde(rename = "ui.switcher.picture")]
    UiSwitcherPicture(crate::phone::Picture),
    /// The apps of the phone that show a page or a list of their own, whole, each time one
    /// changes ([`crate::phone::apps`], like the next three only to a game that answered).
    #[serde(rename = "phone.apps")]
    PhoneApps {
        apps: Vec<crate::phone::apps::Shown>,
    },
    /// What the open list app shows now.
    #[serde(rename = "phone.view")]
    PhoneView(crate::phone::apps::View),
    /// An app is opened, closed, given the keyboard, or told something.
    #[serde(rename = "phone.app")]
    PhoneApp { tell: crate::phone::apps::Tell },
    /// Whose phone it is.
    #[serde(rename = "phone.owner")]
    PhoneOwner(crate::phone::apps::Owner),
    /// What the server wishes of the loading screen and of the camera over the sky, whole
    /// ([`crate::sky`]): only to a game that answered `sky.support`.
    #[serde(rename = "sky")]
    Sky(crate::sky::Wish),
    /// The anti-cheat's words for the player's PC, which the server and the framework pass on
    /// unread ([`crate::guard`], protocol 39).
    #[serde(rename = "guard.ask")]
    GuardAsk { data: String },
    /// Open the field for the server's RCON password ([`crate::console`]), only to a game that
    /// answered `console.support`. `ask` names this opening: the answer carries it, once. `left`: the
    /// last answer was wrong, and this many more may be.
    #[serde(rename = "console.ask")]
    ConsoleAsk {
        ask: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        left: Option<u32>,
    },
    /// The sign-in is over and the field closes: how it ended, and for a locked one how many
    /// seconds it stays so.
    #[serde(rename = "console.told")]
    ConsoleTold {
        result: crate::console::SignIn,
        #[serde(default)]
        seconds: u64,
    },
}

impl ToClient {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        encode(self)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode(bytes)
    }
}
