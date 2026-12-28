// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources are to hear of the entries in a player's phone. Every resource is told; the
//! script keeps what is its own by the entry's number (`romevi-script`'s
//! `api/phoneentries.lua`).

use romevi_session::phone::Target;
use serde_json::{Value, json};

use super::Fired;

/// What happened to an entry, or in a list app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EntryHook {
    /// The app opened: the scripts say what of theirs the player sees.
    Ask,
    /// The entry's own function for one of the next runs: which, in the script's word.
    Run(&'static str),
    Picked,
    Option,
    Button,
    /// An option that is a call was chosen.
    Called,
    /// The player wrote a text, in an entry or in the app.
    Written,
    /// The player asks for it to be deleted.
    Delete,
}

impl EntryHook {
    fn id(self) -> &'static str {
        match self {
            EntryHook::Ask => "romevi:phoneAsk",
            EntryHook::Run(_) => "romevi:phoneRun",
            EntryHook::Picked => "Phone.OnEntryPicked",
            EntryHook::Option => "Phone.OnOptionPicked",
            EntryHook::Button => "Phone.OnEntryButton",
            EntryHook::Called => "Phone.OnCalled",
            EntryHook::Written => "Phone.OnWritten",
            EntryHook::Delete => "Phone.OnEntryDelete",
        }
    }

    /// The script's word for it, for the entry's own function.
    fn word(self) -> &'static str {
        match self {
            EntryHook::Ask => "ask",
            EntryHook::Run(word) => word,
            EntryHook::Picked => "picked",
            EntryHook::Option => "option",
            EntryHook::Button => "button",
            EntryHook::Called => "called",
            EntryHook::Written => "written",
            EntryHook::Delete => "delete",
        }
    }
}

/// One of them: `entry` 0 for none; `option` from 1, 0 for none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EntryFired {
    pub(crate) player: u64,
    pub(crate) hook: EntryHook,
    pub(crate) app: Target,
    pub(crate) entry: u32,
    pub(crate) option: u32,
    pub(crate) text: String,
}

impl EntryFired {
    pub(super) fn of(player: u64, hook: EntryHook, app: Target) -> Self {
        Self {
            player,
            hook,
            app,
            entry: 0,
            option: 0,
            text: String::new(),
        }
    }

    pub(super) fn with(self, entry: u32) -> Self {
        Self { entry, ..self }
    }

    /// It, and before it the entry's own function run.
    pub(super) fn heard(self) -> [Fired; 2] {
        let run = Self {
            hook: EntryHook::Run(self.hook.word()),
            ..self.clone()
        };
        [Fired::Entry(run), Fired::Entry(self)]
    }

    /// The hook's id and its arguments.
    pub(crate) fn hook(&self) -> (&'static str, Vec<Value>) {
        let app = match &self.app {
            Target::Stock(word) => json!(word),
            Target::App(id) => json!(id),
        };
        let mut args = vec![json!(self.player), app];
        if self.hook != EntryHook::Ask {
            args.extend([json!(self.entry), json!(self.option), json!(self.text)]);
        }
        if let EntryHook::Run(word) = self.hook {
            args.push(json!(word));
        }
        (self.hook.id(), args)
    }
}
