// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The files a configuration is in: the starters, what they include, and which file wins.
use super::*;

#[test]
fn the_starter_files_load_as_written() {
    let folder = Scratch::new();
    let written = Settings::initialize(&folder.0).unwrap();
    let names = [CONFIG_FILE, PERMISSIONS_FILE, SECRETS_FILE];
    let all = [CONFIG_FILE, PERMISSIONS_FILE, SECRETS_FILE, MODS_FILE];
    let spawn = SPAWN_RESOURCE.map(|(path, _)| path);
    let paths = all.iter().chain(&spawn).map(|path| folder.0.join(path));
    assert_eq!(written, paths.collect::<Vec<_>>());
    let settings = folder.load().unwrap();
    let root = folder.0.canonicalize().unwrap();
    assert_eq!(settings.hostname.as_deref(), Some("My ROME VI server"));
    assert_eq!(settings.capacity, Some(8));
    assert_eq!(settings.voice_radius, Some(30.0));
    assert_eq!(settings.world_weather, None);
    assert_eq!(settings.license_key, None);
    assert_eq!(settings.starts, strings(&["spawnmanager"]));
    assert_eq!(settings.files, strings(&names));
    assert_eq!(settings.config_directory, root);
    assert_eq!(settings.resources, root.join("resources"));
    let db = root.join("db");
    assert_eq!(settings.accounts, db.join("profiles.redb"));
    assert_eq!(settings.script_database, db.join("framework.sqlite"));
    assert_eq!(settings.world_database, db.join("world.sqlite"));
    assert!(!db.exists(), "reading makes nothing");
    assert_eq!(settings.open_secrets(), None, "only the owner reads them");
}

#[test]
fn an_owner_s_files_are_never_replaced() {
    let own = "[server]\nname = \"Mine\"\n";
    let folder = Scratch::with(&[(CONFIG_FILE, own)]);
    // A resource of the owner's own by that name, without the starter's files.
    fs::create_dir_all(folder.0.join("resources/spawnmanager")).unwrap();
    assert_eq!(Settings::initialize(&folder.0).unwrap().len(), 3);
    assert!(Settings::initialize(&folder.0).unwrap().is_empty());
    assert_eq!(fs::read_to_string(folder.0.join(CONFIG_FILE)).unwrap(), own);
}

#[cfg(unix)]
#[test]
fn secrets_others_can_read_are_warned_of() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Scratch::with(&[(CONFIG_FILE, ""), (SECRETS_FILE, "")]);
    let path = folder.0.join(SECRETS_FILE);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let warning = folder.load().unwrap().open_secrets().unwrap();
    assert!(warning.contains("chmod 600 secrets.toml"), "{warning}");
}

#[test]
fn files_saved_by_windows_editors_load() {
    let folder = Scratch::new();
    let text = b"include = [\"permissions.toml\"]\r\n[server]\r\nname = \"Caf\xC3\xA9\"\r\n";
    folder.write(CONFIG_FILE, [&[0xEF, 0xBB, 0xBF][..], text].concat());
    // Windows PowerShell's `>`: UTF-16 with a byte order mark.
    let mut utf16 = vec![0xFF, 0xFE];
    let start = "[resources]\r\nstart = [\"core\"]\r\n";
    utf16.extend(start.encode_utf16().flat_map(u16::to_le_bytes));
    folder.write(PERMISSIONS_FILE, utf16);
    let settings = folder.load().unwrap();
    assert_eq!(settings.hostname.as_deref(), Some("Café"));
    assert_eq!(settings.starts, strings(&["core"]));

    folder.write(PERMISSIONS_FILE, b"# caf\xE9\n");
    assert_eq!(
        folder.problems(),
        ["permissions.toml: line 1 is not UTF-8 text: save the file as UTF-8 in your editor"]
    );
}

#[test]
fn the_file_that_includes_wins_and_lists_add_up() {
    let folder = Scratch::with(&[
        (
            CONFIG_FILE,
            "include = [\"base.toml\", \"more/city.toml\"]\n\
             [server]\nname = \"Mine\"\n[voice]\nradius = 10\n[variables]\nlocale = \"en\"\n\
             [resources]\nstart = [\"own\", \"base\"]\n[network]\nstun = [\"own:1\"]\n",
        ),
        (
            "base.toml",
            "[server]\nname = \"Base\"\nmax_players = 5\n[resources]\nstart = [\"base\", \"chat\"]\n\
             [network]\nstun = [\"base:1\", \"base:2\"]\n[players]\nblocked_names = [\"one\"]\n\
             [visibility.occluders.wall]\ncenter = [0, 0, 0]\nsize = [1, 1, 1]\n\
             [permissions.group.mod]\nallow = [\"command.kick\"]\n",
        ),
        (
            "more/city.toml",
            "include = [\"base.toml\"]\n[server]\nmax_players = 6\n[players]\nblocked_names = [\"two\"]\n\
             [variables]\nlocale = \"de\"\n[visibility.occluders.wall]\ncenter = [9, 0, 0]\nsize = [1, 1, 1]\n\
             [permissions.group.mod]\nallow = [\"command.ban\"]\n",
        ),
        (SECRETS_FILE, "[variables]\nlocale = \"fr\"\n"),
    ]);
    let settings = folder.load().unwrap();
    assert_eq!(settings.hostname.as_deref(), Some("Mine"));
    assert_eq!(settings.capacity, Some(6), "a later include wins");
    assert_eq!(settings.voice_radius, Some(10.0));
    assert_eq!(settings.starts, strings(&["base", "chat", "own"]));
    assert_eq!(settings.blocked_names, strings(&["one", "two"]));
    let value = |name: &str| {
        let found = settings.convars.iter().find(|(known, _)| known == name);
        found.map(|(_, value)| value.as_str())
    };
    assert_eq!(
        value("sv_stun"),
        Some("own:1"),
        "a setting's list is one value"
    );
    assert_eq!(value("locale"), Some("fr"), "the secrets count last");
    let [wall] = &settings.occluders[..] else {
        panic!("{:?}", settings.occluders);
    };
    assert_eq!(wall.center, [9.0, 0.0, 0.0]);
    let group = strings(&["group.mod"]);
    assert!(settings.permissions.allowed(&group, "command.kick"));
    assert!(settings.permissions.allowed(&group, "command.ban"));
    // Each file is read once, and what replaced what is said without a value.
    assert_eq!(
        settings.files,
        strings(&[CONFIG_FILE, "base.toml", "more/city.toml", SECRETS_FILE])
    );
    let root = folder.0.canonicalize().unwrap();
    let reading = read(&REGISTRY, &root, &root.join(CONFIG_FILE), true);
    let count = |says: fn(&Says) -> bool, list: &[statement::Statement]| {
        list.iter()
            .filter(|statement| says(&statement.says))
            .count()
    };
    let names = |says: &Says| matches!(says, Says::Name(_));
    let words = |says: &Says| matches!(says, Says::BlockedName(_));
    assert_eq!(count(names, &reading.statements), 2);
    assert_eq!(
        statement::replaced(&reading.statements),
        [
            "more/city.toml replaces what base.toml says of server.max_players, visibility.occluders.wall",
            "server.toml replaces what base.toml says of server.name, network.stun",
            "server.toml replaces what more/city.toml says of variables.locale",
            "secrets.toml replaces what server.toml says of variables.locale",
        ]
    );
    // On a running server only the last value of a key is applied; what adds up all counts.
    let applied = last_of_each(reading.statements);
    assert_eq!((count(names, &applied), count(words, &applied)), (1, 2));
}

#[test]
fn an_include_is_a_toml_file_of_the_server_s_folder() {
    let folder = Scratch::with(&[
        (
            "server/server.toml",
            "include = [\"missing.toml\", \"../outside.toml\", \"old.cfg\", \"secrets.toml\", 5]\n",
        ),
        ("outside.toml", ""),
        ("server/old.cfg", ""),
        ("server/secrets.toml", ""),
    ]);
    let load = || Settings::load(&folder.0.join("server/server.toml"), &REGISTRY);
    let error = load().unwrap_err().to_string();
    for wanted in [
        "server.toml:1:12: there is no file missing.toml in the server's folder",
        "server.toml:1:28: ../outside.toml is outside the server's folder",
        "server.toml:1:47: old.cfg is not a .toml file",
        "server.toml:1:58: secrets.toml is read by itself when it is there",
        "server.toml:1:74: include lists file names in quotes",
    ] {
        assert!(error.contains(wanted), "{wanted}\n{error}");
    }
    folder.write("server/server.toml", "include = \"a.toml\"\n");
    let error = load().unwrap_err().to_string();
    assert!(error.contains("include takes a list"), "{error}");
}

#[test]
fn files_include_one_another_so_deep_and_never_in_a_circle() {
    let folder = Scratch::with(&[
        (CONFIG_FILE, "include = [\"a.toml\"]"),
        ("a.toml", "\ninclude = [\"server.toml\"]"),
    ]);
    assert_eq!(
        folder.problems(),
        ["a.toml:2:12: server.toml would include itself, directly or through another file"]
    );
    // As many files as may be open at once, and one more.
    let chain = |count: usize| {
        let folder = Scratch::new();
        let name = |n: usize| match n {
            0 => CONFIG_FILE.to_owned(),
            n => format!("f{n}.toml"),
        };
        for n in 0..count - 1 {
            folder.write(&name(n), format!("include = [\"{}\"]", name(n + 1)));
        }
        folder.write(&name(count - 1), "[server]\nname = \"deepest\"");
        folder
    };
    let deepest = chain(super::super::files::MAX_DEPTH).load().unwrap();
    assert_eq!(deepest.hostname.as_deref(), Some("deepest"));
    assert_eq!(
        chain(super::super::files::MAX_DEPTH + 1).problems(),
        ["f7.toml:1:12: files include one another at most 8 deep"]
    );
}

#[test]
fn a_file_has_a_largest_size() {
    let folder = Scratch::new();
    let largest = usize::try_from(document::MAX_FILE).unwrap();
    folder.write(CONFIG_FILE, "#".repeat(largest));
    folder.load().unwrap();
    folder.write(CONFIG_FILE, "#".repeat(largest + 1));
    assert_eq!(folder.problems(), ["server.toml: it is over 64 KiB"]);
}

/// Every way a published server's files may name a key that is gone: the server starts, and the
/// log says of each line once that it counts for nothing.
#[test]
fn a_key_that_is_gone_is_said_and_stops_nothing() {
    let text = "directory_endpoint = \"203.0.113.5:4000\"\n\
        [updates]\nautomatic = false\nsv_autoupdate = \"sometimes\"\n\
        [network]\ndirectory_endpoint = \"\"\n\
        [variables]\nsv_autoupdate = true\nmine = 1\n";
    let folder = Scratch::with(&[(CONFIG_FILE, text)]);
    let settings = folder.load().unwrap();
    assert_eq!(settings.convars, [("mine".to_owned(), "1".to_owned())]);
    let reading = files::read(&REGISTRY, &folder.0, &folder.0.join(CONFIG_FILE), true);
    let places: Vec<&str> = reading
        .notes
        .iter()
        .filter_map(|note| note.split(' ').next())
        .collect();
    assert_eq!(
        places,
        [
            "server.toml:1:1:",
            "server.toml:3:1:",
            "server.toml:4:1:",
            "server.toml:6:1:",
            "server.toml:8:1:"
        ]
    );
    assert!(reading.notes[1].contains("always installs newer builds"));
    assert!(reading.notes[3].contains("server_list under [network]"));
}

/// `automatic` is gone from [updates] alone: elsewhere it is a mistake like any other.
#[test]
fn a_gone_key_in_another_table_is_unknown() {
    assert_eq!(problems_of("[server]\nautomatic = true").len(), 1);
}

/// A file of the build before may still name the switches that are gone: the server starts, and
/// the log says of each line once that it counts for nothing.
#[test]
fn switches_that_are_gone_are_said_and_stop_nothing() {
    let text = "[game]\nstamina = false\nstory_door_locks = true\ncharacter_wheel = true\npolice = true\n\
        [variables]\nstamina = \"off\"\n";
    let folder = Scratch::with(&[(CONFIG_FILE, text)]);
    let settings = folder.load().unwrap();
    assert_eq!(settings.convars, [("police".to_owned(), "on".to_owned())]);
    let reading = files::read(&REGISTRY, &folder.0, &folder.0.join(CONFIG_FILE), true);
    assert_eq!(reading.notes.len(), 4);
    assert!(reading.notes[0].starts_with("server.toml:2:1: stamina: it is no longer a setting"));
    assert!(
        reading.notes[1].contains("always open"),
        "{:?}",
        reading.notes
    );
}
