// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! ROME VI's home: its logs, its settings and the saves of servers, whatever version runs. The updater
//! puts the versions there too.

use std::path::PathBuf;

/// Names another home: for a package tried on this PC. What is in it still needs its signature.
pub const HOME_VARIABLE: &str = "ROMEVI_MOD_HOME";
/// The home under the user's local application data.
const HOME: [&str; 2] = ["ROME VI", "mod"];
/// The home: the one named, else the user's; none without either.
pub fn home(named: Option<PathBuf>, local: Option<PathBuf>) -> Option<PathBuf> {
    named
        .filter(|path| path.is_absolute())
        .or_else(|| local.map(|local| HOME.iter().fold(local, |path, part| path.join(part))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_is_the_users_unless_a_full_path_is_named() {
        let local = std::env::temp_dir();
        let users = local.join("ROME VI").join("mod");
        assert_eq!(home(None, Some(local.clone())), Some(users.clone()));
        assert_eq!(
            home(Some("relative".into()), Some(local.clone())),
            Some(users)
        );
        let named = local.join("elsewhere");
        assert_eq!(home(Some(named.clone()), None), Some(named));
        assert_eq!(home(None, None), None);
    }
}
