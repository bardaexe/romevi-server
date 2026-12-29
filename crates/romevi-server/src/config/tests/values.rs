// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every kind of value, and what the server keeps for it.
use super::*;

/// A value of each kind a setting takes, as the console writes it, that is not its default
/// where there is a choice.
fn sample(setting: &Setting) -> String {
    let default = setting.default.shown().unwrap_or_default();
    match setting.takes {
        Takes::Switch if default == "on" => "off".to_owned(),
        Takes::Switch => "on".to_owned(),
        Takes::Whole(low, high, _) if default == high.to_string() => low.to_string(),
        Takes::Whole(_, high, _) => high.to_string(),
        Takes::Number(low, high, _) => ((low + high) / 4.0).max(low).to_string(),
        Takes::Choice(words) => (*words.last().unwrap()).to_owned(),
        Takes::Text if setting.secret => String::new(),
        Takes::Text => "https://example.com/a \"b\" \\c".to_owned(),
        Takes::List { .. } => "one:1 two:2".to_owned(),
        Takes::Points { .. } => "1 2.5 -3 90, 4 5 6".to_owned(),
    }
}

/// The value the settings keep for `name` with the variables.
fn value<'a>(settings: &'a Settings, name: &str) -> Option<&'a str> {
    let found = settings.convars.iter().find(|(known, _)| known == name);
    found.map(|(_, value)| value.as_str())
}

#[test]
fn every_setting_reads_as_the_console_writes_it() {
    for setting in REGISTRY.settings() {
        let text = sample(setting);
        setting.check(&text).unwrap();
        let file = if setting.secret {
            SECRETS_FILE
        } else {
            CONFIG_FILE
        };
        let lines = typed::lines(setting.place, &typed::written(setting.takes, &text));
        let settings = Settings::check_text(file, &lines, &REGISTRY)
            .unwrap_or_else(|problems| panic!("{lines}\n{problems}"));
        // Those the server keeps itself have fields of their own.
        let kept = [
            "license_key",
            "sv_relay_secret",
            "rcon_password",
            "database_password",
            "development_mode",
            "verbosity",
            "voice_radius",
            "world_weather",
        ];
        if kept.contains(&setting.name) {
            assert!(settings.convars.is_empty(), "{}", setting.name);
        } else {
            assert_eq!(settings.convars, [(setting.name.to_owned(), text)]);
        }
    }
}

#[test]
fn the_server_keeps_some_settings_itself() {
    let settings = read_one(
        "[server]\nname = \"Café\"\nmax_players = 64\ndevelopment = true\nverbosity = \"warn\"\n\
         [network]\nlisten = \"0.0.0.0:46061\"\n[voice]\nradius = 100\n\
         [world]\nweather = 669657108\n[players]\nblocked_names = [\"badword\", \"other\"]",
    );
    assert_eq!(settings.hostname.as_deref(), Some("Café"));
    assert_eq!(settings.capacity, Some(64));
    assert!(settings.development);
    assert_eq!(settings.verbosity, Some(crate::log::Level::Warn));
    assert_eq!(settings.listen(), "0.0.0.0:46061".parse().unwrap());
    assert_eq!(settings.voice_radius, Some(100.0));
    assert_eq!(settings.world_weather, Some(669657108));
    assert_eq!(settings.blocked_names, strings(&["badword", "other"]));
    let nothing = read_one("");
    let default = romevi_session::DEFAULT_ADDRESS.parse().unwrap();
    assert_eq!(nothing.listen(), default);
    assert_eq!((nothing.voice_radius, nothing.verbosity), (None, None));
}

#[test]
fn numbers_are_read_in_every_way_toml_writes_them() {
    let settings = read_one(
        "[visibility]\nrays = 1_000\nmargin = 2.50\nnear = 7\n[money]\nstart_cash = 0xff\n\
         [death]\nrespawn_points = [[1, 2.5, -3], [4, 5, 6, 90.0]]",
    );
    assert_eq!(value(&settings, "visibility_rays"), Some("1000"));
    assert_eq!(value(&settings, "visibility_margin"), Some("2.5"));
    assert_eq!(value(&settings, "visibility_near"), Some("7"));
    assert_eq!(value(&settings, "money_start_cash"), Some("255"));
    let points = value(&settings, "death_respawn_points");
    assert_eq!(points, Some("1 2.5 -3, 4 5 6 90"));
}

#[test]
fn resources_start_in_the_order_first_named() {
    let settings = read_one(
        "[resources]\nstart = [\n  \"base\", # first\n  \"core\", \"base\",\n  \"[gameplay]\", \"[my scripts]\",\n]",
    );
    assert_eq!(
        settings.starts,
        strings(&["base", "core", "[gameplay]", "[my scripts]"])
    );
}

#[test]
fn boxes_that_block_sight_are_tables_with_a_name() {
    let settings = read_one(
        "[visibility.occluders.wall]\ncenter = [1, 2.5, -3]\nsize = [10, 0.5, 4]\n\
         [visibility.occluders.\"back room\"]\ncenter = [0, 0, 0]\nsize = [1, 1, 1]\nheading = 90",
    );
    let [wall, room] = &settings.occluders[..] else {
        panic!("{:?}", settings.occluders);
    };
    assert_eq!((wall.name.as_str(), wall.heading), ("wall", 0.0));
    assert_eq!(wall.center, [1.0, 2.5, -3.0]);
    assert_eq!(wall.size, [10.0, 0.5, 4.0]);
    assert_eq!((room.name.as_str(), room.heading), ("back room", 90.0));
}

#[test]
fn zones_free_of_street_events_are_tables_with_a_name() {
    let settings = read_one(
        "[world_events]\nenabled = true\n\
         [world_events.free_zones.spawn]\ncenter = [250, -1200.5, 8]\nradius = 150\n\
         [world_events.free_zones.\"market:1\"]\ncenter = [0, 0, 0]\nradius = 1",
    );
    let [spawn, market] = &settings.event_zones[..] else {
        panic!("{:?}", settings.event_zones);
    };
    assert_eq!((spawn.name.as_str(), spawn.radius), ("spawn", 150.0));
    assert_eq!(spawn.centre, [250.0, -1200.5, 8.0]);
    assert_eq!(market.name, "market:1");
    assert_eq!(value(&settings, "world_events"), Some("on"));
}

#[test]
fn variables_are_the_owner_s_own_names() {
    let settings = read_one(
        "[variables]\nlocale = \"en\"\n\"ox:locale\" = \"en\"\nmotd = \"\"\n\
         [variables.garage]\nprice = 750\ntax = 0.5\nopen_at_night = false\n\"a.b\" = 1",
    );
    let pairs = [
        ("locale", "en"),
        ("ox:locale", "en"),
        ("motd", ""),
        ("garage.price", "750"),
        ("garage.tax", "0.5"),
        ("garage.open_at_night", "false"),
        ("garage.a.b", "1"),
    ];
    let expected: Vec<(String, String)> = pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    assert_eq!(settings.convars, expected);
    assert!(settings.secret_variables.is_empty());

    let longest = "x".repeat(MAX_VARIABLE_VALUE);
    read_one(&format!("[variables]\nlong = \"{longest}\""));
    let too_long = problems_of(&format!("[variables]\nlong = \"{longest}x\""));
    assert!(too_long[0].contains("up to 1024 characters"));
    let many = |count: usize| {
        let lines = (0..count).map(|n| format!("v{n} = {n}\n"));
        format!("[variables]\n{}", lines.collect::<String>())
    };
    let most = read_one(&many(MAX_VARIABLES));
    assert_eq!(most.convars.len(), MAX_VARIABLES);
    let too_many = problems_of(&many(MAX_VARIABLES + 1));
    assert_eq!(too_many, ["server.toml:258:8: at most 256 variables"]);
}

#[test]
fn secrets_are_read_from_their_own_file_and_never_shown() {
    let secret = "romevi_rs_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
    let text = format!(
        "[server]\nlicense_key = \"romevi_sk_abc\"\n[network]\nrelay_secret = \"{secret}\"\n\
         [variables]\ndatabase = \"mysql://hidden\""
    );
    let settings = Settings::check_text(SECRETS_FILE, &text, &REGISTRY).unwrap();
    assert_eq!(settings.license_key.as_deref(), Some("romevi_sk_abc"));
    let kept = settings.relay_secret.as_ref().map(|kept| kept.text());
    assert_eq!(kept.map(|text| text.to_string()), Some(secret.to_owned()));
    assert_eq!(settings.secret_variables, strings(&["database"]));
    assert_eq!(settings.convars.len(), 1, "no secret is a variable");

    let password = "[database]\npassword = \"hunter2\"";
    let settings = Settings::check_text(SECRETS_FILE, password, &REGISTRY).unwrap();
    assert!(settings.database_password.is_some() && settings.convars.is_empty());
    assert!(!format!("{settings:?}").contains("hunter2"));

    // Empty ones: none yet.
    let empty = "[server]\nlicense_key = \"\"\n[network]\nrelay_secret = \"\"";
    let none = Settings::check_text(SECRETS_FILE, empty, &REGISTRY).unwrap();
    assert!(none.license_key.is_none() && none.relay_secret.is_none());

    let wrong = "[server]\nlicense_key = \"hunter2hunter2\"\n[network]\nrelay_secret = \"hunter2\"\n\
                 [variables]\nvisibility_rays = \"hunter2\"\nlist = [\"hunter2\"]\n\
                 deep = { a = { b = \"hunter2\" } }";
    let problems = problems_in(SECRETS_FILE, wrong);
    assert_eq!(problems.len(), 5, "{problems:?}");
    assert!(problems.iter().all(|line| !line.contains("hunter2")));
}

#[test]
fn a_value_is_written_as_the_file_takes_it() {
    let written = typed::written;
    assert_eq!(written(Takes::Switch, "1"), "true");
    assert_eq!(written(Takes::Switch, "off"), "false");
    assert_eq!(written(Takes::Choice(&["on", "log"]), "ON"), "\"on\"");
    assert_eq!(written(Takes::Text, "a \"b\"\\"), "\"a \\\"b\\\"\\\\\"");
    let list = Takes::List { most: 4 };
    assert_eq!(written(list, "a:1  b:2"), "[\"a:1\", \"b:2\"]");
    let points = Takes::Points { most: 4 };
    assert_eq!(
        written(points, "1 2 3, 4 5 6 90"),
        "[[1, 2, 3], [4, 5, 6, 90]]"
    );
    assert_eq!(written(points, ""), "[]");
}
