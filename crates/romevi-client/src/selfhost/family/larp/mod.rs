// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The family of runtimes that map a prepared copy of the title with the Windows loader and run its
//! entry point themselves.

pub mod carried;
pub mod title;

/// The family's name in a runtime's description.
pub const NAME: &str = "larp";

#[cfg(all(windows, target_arch = "x86_64"))]
mod trigger;

#[cfg(all(windows, target_arch = "x86_64"))]
mod driver {
    use std::path::{Path, PathBuf};

    use romevi_abi::runtimes::Runtime;

    use super::{carried, trigger};
    use crate::platform::companion::Settings;
    use crate::platform::settings;
    use crate::selfhost::family::{Family, Title};
    use crate::selfhost::{gameinput, present, window};

    pub(in crate::selfhost) struct Larp;

    impl Family for Larp {
        fn find_title(&self, held: bool) -> Result<(), String> {
            trigger::watch_for_the_title(held)
        }

        /// It presents on a DXGI swap chain.
        fn present_hook(&self) {
            present::install();
        }

        /// Its program's own imports; the window's procedure follows with the swap chain.
        fn input_layers(&self) {
            window::install_imports();
        }

        fn title_input(&self, title: &Title) -> Result<(), String> {
            let slot = title.input.ok_or("the title imports no GameInput")?;
            // SAFETY: the title's bound import slot; no title code has run.
            unsafe { gameinput::install(title.base + slot as usize) }
        }

        /// The folder a variable names, and the runtime's own ones unless it was told to load from the
        /// named one alone.
        fn mods_folders(&self, runtime: &Runtime, beside: &Path) -> Vec<PathBuf> {
            let mods = &runtime.description.mods;
            let named = mods.variable.as_deref().and_then(settings::path);
            let named = named.filter(|path| !path.as_os_str().is_empty());
            let only = runtime.release.switches.only_mods_folder.as_deref();
            let alone = named.is_some() && only.is_some_and(settings::switch);
            let above = beside.parent().filter(|_| mods.above);
            let users = settings::path("LOCALAPPDATA").filter(|_| mods.user);
            let own = above
                .map(|above| above.join(&mods.folder))
                .into_iter()
                .chain([beside.join(&mods.folder)])
                .chain(users.map(|base| {
                    base.join(&runtime.description.folders.user)
                        .join(&mods.folder)
                }));
            named.into_iter().chain(own.filter(|_| !alone)).collect()
        }

        fn carried(&self, runtime: &Runtime, beside: &Path) -> Vec<Settings> {
            data_folder(runtime, beside)
                .map(|data| carried::from(&data, &runtime.description.settings.file))
                .unwrap_or_default()
        }

        fn settings_file(&self, runtime: &Runtime, beside: &Path) -> Option<Settings> {
            let data = data_folder(runtime, beside)?;
            let parts = &runtime.description.settings.file;
            Some(Settings {
                file: parts.iter().fold(data, |at, part| at.join(part)),
                place: parts.join("/"),
            })
        }
    }

    /// The data folder: the one a variable names, else the one beside the program when it is there and
    /// the runtime uses it, else the user's.
    fn data_folder(runtime: &Runtime, beside: &Path) -> Option<PathBuf> {
        let folders = &runtime.description.folders;
        let named = settings::path(&folders.data).filter(|path| !path.as_os_str().is_empty());
        let portable = || {
            Some(beside.join(&folders.data_name)).filter(|path| folders.portable && path.is_dir())
        };
        let users = || {
            let base = settings::path("LOCALAPPDATA")?;
            Some(base.join(&folders.user).join(&folders.data_name))
        };
        named.or_else(portable).or_else(users)
    }
}
#[cfg(all(windows, target_arch = "x86_64"))]
pub(in crate::selfhost) use driver::Larp;
