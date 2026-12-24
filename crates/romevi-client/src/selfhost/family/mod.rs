// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a runtime needs of its own code, behind one trait: how its title is found and when the
//! framework may attach, where a frame can be drawn, how the input is held, which mods it loaded. A
//! runtime of a family that is here is a description alone (`romevi_abi::runtimes`); one of another
//! family is a folder beside [`larp`].

pub mod larp;

#[cfg(all(windows, target_arch = "x86_64"))]
mod driver {
    use std::path::{Path, PathBuf};

    use romevi_abi::runtimes::Runtime;

    use super::larp;
    use crate::platform::companion::Settings;

    /// The title as the runtime mapped it, checked.
    #[derive(Debug)]
    pub(in crate::selfhost) struct Title {
        pub(in crate::selfhost) base: usize,
        pub(in crate::selfhost) size: usize,
        pub(in crate::selfhost) blake3: [u8; 32],
        /// The import its input comes through, from the base.
        pub(in crate::selfhost) input: Option<u32>,
    }

    /// One family of runtimes.
    pub(in crate::selfhost) trait Family: Sync {
        /// Find the title, now or when it is mapped, and attach to it once, before its first
        /// instruction ([`crate::selfhost::attach::attach`]). `held`: it is mapped, and its thread
        /// waits at its entry point.
        fn find_title(&self, held: bool) -> Result<(), String>;
        /// Every frame of the game comes by before it is presented.
        fn present_hook(&self);
        /// What the runtime itself reads of the keyboard and mouse comes by first.
        fn input_layers(&self);
        /// What the title reads of pads, keys and mouse comes by first.
        fn title_input(&self, title: &Title) -> Result<(), String>;
        /// The folders the runtime loaded mods from; its program lies in `beside`.
        fn mods_folders(&self, runtime: &Runtime, beside: &Path) -> Vec<PathBuf>;
        /// The runtime's settings file in this run.
        fn settings_file(&self, runtime: &Runtime, beside: &Path) -> Option<Settings>;
        /// What else of the player's data a server's start takes with it, where it is now: their
        /// settings in the game and their answers to its first pages, never their story.
        fn carried(&self, runtime: &Runtime, beside: &Path) -> Vec<Settings>;
    }

    /// The code of the family a description names.
    pub(in crate::selfhost) fn of(name: &str) -> Option<&'static dyn Family> {
        (name == larp::NAME).then_some(&larp::Larp)
    }
}
#[cfg(all(windows, target_arch = "x86_64"))]
pub(super) use driver::{Family, Title, of};

#[cfg(test)]
mod tests {
    #[test]
    fn every_description_names_a_family_that_is_here() {
        for runtime in romevi_abi::runtimes::all() {
            assert_eq!(runtime.family, super::larp::NAME, "{}", runtime.id);
        }
    }
}
