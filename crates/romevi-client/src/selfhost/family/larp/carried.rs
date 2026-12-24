// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What of the player's data goes with them into a server's start, whose own data folder is empty: their
//! settings in the game and the answers they gave its setup and legal pages. Without them they meet those
//! pages at every join. Their story never goes.
//!
//! The runtimes of this family keep the title's saves in `saves/<user>/<service>/<name>~<hash>`, a folder
//! for each container with nothing outside that names it, and its own files in `storage`.

use std::path::Path;

use crate::platform::companion::Settings;

const SAVES: &str = "saves";
/// The container of the player's settings, before the hash of its name.
const SETTINGS_CONTAINER: &str = "SettingsProfileSettings~";
/// The title's file of the picture and sound settings.
const TITLE_SETTINGS: [&str; 3] = ["storage", "settings", "settings.xml"];

/// What is there to carry in the data folder `data`. `settings_file`: the runtime's settings file in it,
/// in the title's own folder.
pub fn from(data: &Path, settings_file: &[String]) -> Vec<Settings> {
    let Some((title, [_, ..])) = settings_file.split_first() else {
        return Vec::new();
    };
    let folder = data.join(title);
    let mut found = Vec::new();
    let settings = TITLE_SETTINGS
        .iter()
        .fold(folder.clone(), |at, part| at.join(part));
    if settings.is_file() {
        found.push(Settings {
            file: settings,
            place: format!("{title}/{}", TITLE_SETTINGS.join("/")),
        });
    }
    for user in folders(&folder.join(SAVES)) {
        for service in folders(&folder.join(SAVES).join(&user)) {
            let containers = folder.join(SAVES).join(&user).join(&service);
            for name in folders(&containers) {
                if name.starts_with(SETTINGS_CONTAINER) {
                    found.push(Settings {
                        file: containers.join(&name),
                        place: format!("{title}/{SAVES}/{user}/{service}/{name}"),
                    });
                }
            }
        }
    }
    found
}

/// The names of the folders in `folder`, in order; not links.
fn folders(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_go_and_the_story_stays() {
        let data = std::env::temp_dir().join(format!("romevi-carried-{}", std::process::id()));
        let file = ["title".to_owned(), "settings.ini".to_owned()];
        assert!(from(&data, &file).is_empty(), "nothing is there yet");
        let saves = data.join("title/saves/user/service");
        for container in ["SettingsProfileSettings~0a", "Player~0b"] {
            std::fs::create_dir_all(saves.join(container).join("v1")).unwrap();
        }
        std::fs::create_dir_all(data.join("title/storage/settings")).unwrap();
        std::fs::write(data.join("title/storage/settings/settings.xml"), "x").unwrap();
        let carried = from(&data, &file);
        let places: Vec<&str> = carried.iter().map(|one| one.place.as_str()).collect();
        assert_eq!(
            places,
            [
                "title/storage/settings/settings.xml",
                "title/saves/user/service/SettingsProfileSettings~0a"
            ]
        );
        assert!(carried.iter().all(|one| one.file.exists()));
        std::fs::remove_dir_all(&data).unwrap();
    }
}
