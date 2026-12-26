// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::console::REGISTRY;

/// A folder of its own under the system's temporary folder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!(
            "romevi-config-test-{:016x}",
            u64::from_le_bytes(random)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs one line, cut as server.cfg cuts it, on `settings`.
fn run(settings: &mut Settings, line: &str) -> anyhow::Result<()> {
    let args = words(line)?;
    settings.directive(&REGISTRY, Path::new("."), &args, &mut Vec::new())
}

fn fails(line: &str) -> String {
    let mut settings = Settings::default();
    format!("{:#}", run(&mut settings, line).expect_err(line))
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

#[test]
fn lines_are_cut_into_words_as_server_cfg_files_expect() {
    assert_eq!(
        words(r#"sv_hostname "Leonida #1 // RP" # comment"#).unwrap(),
        strings(&["sv_hostname", "Leonida #1 // RP"])
    );
    assert_eq!(
        words(r#"set world_population "D:\Server\world.json""#).unwrap()[2],
        r"D:\Server\world.json"
    );
    assert!(words("ensure core; ensure other").is_err());
    assert_eq!(
        words(r#"set motd "hello world" // a comment"#).unwrap(),
        strings(&["set", "motd", "hello world"])
    );
    // Single quotes, and the other quote inside.
    assert_eq!(
        words(r#"set greeting 'say "hi" # now'"#).unwrap(),
        strings(&["set", "greeting", r#"say "hi" # now"#])
    );
    assert_eq!(words(r#"x "it's""#).unwrap(), strings(&["x", "it's"]));
    // Escapes: the opening quote and the backslash only.
    assert_eq!(
        words(r#"x "a \"b\" \\ c" 'it\'s'"#).unwrap(),
        strings(&["x", r#"a "b" \ c"#, "it's"])
    );
    // Quoted parts join the characters around them.
    assert_eq!(words(r#"abc"d e"f"#).unwrap(), strings(&["abcd ef"]));
    assert_eq!(
        words(r#"set license_key """#).unwrap(),
        strings(&["set", "license_key", ""])
    );
    assert_eq!(words("  # only a comment").unwrap(), Vec::<String>::new());
    assert_eq!(words("// also a comment").unwrap(), Vec::<String>::new());
    assert_eq!(words("   \t ").unwrap(), Vec::<String>::new());
    assert_eq!(words("").unwrap(), Vec::<String>::new());
    assert_eq!(
        words("ensure a/b next#comment").unwrap(),
        strings(&["ensure", "a/b", "next"])
    );
    let error = words(r#"sv_hostname "open"#).unwrap_err().to_string();
    assert_eq!(error, "unterminated quoted value");
    let error = words("ensure core; ensure other").unwrap_err().to_string();
    assert_eq!(error, "use one directive per line");
    // A semicolon inside quotes is only a character.
    assert_eq!(words(r#"x "a;b""#).unwrap(), strings(&["x", "a;b"]));
}

#[test]
fn resources_start_in_the_order_first_named() {
    for directive in ["ensure", "start"] {
        let mut settings = Settings::default();
        for name in ["base", "core", "base", "[gameplay]", "[my scripts]"] {
            run(&mut settings, &format!("{directive} \"{name}\"")).unwrap();
        }
        assert_eq!(
            settings.starts,
            strings(&["base", "core", "[gameplay]", "[my scripts]"])
        );
        assert!(
            fails(&format!("{directive} PolyZone")).contains("has capital letters"),
            "{directive}"
        );
        assert!(run(&mut settings, &format!("{directive} [a/b]")).is_err());
        assert!(fails(directive).contains(&format!("{directive} takes one resource name")));
        assert!(run(&mut settings, &format!("{directive} a b")).is_err());
    }
    // No count is too many: 300 names start, each once, in order.
    const MANY: usize = 300;
    let mut settings = Settings::default();
    for n in 0..MANY {
        run(&mut settings, &format!("ensure r{n}")).unwrap();
    }
    run(&mut settings, "ensure r0").unwrap();
    assert_eq!(settings.starts.len(), MANY);
    assert_eq!(settings.starts[MANY - 1], format!("r{}", MANY - 1));
}

#[test]
fn a_setting_written_without_set_is_read_as_a_set_line() {
    let mut bare = Settings::default();
    run(&mut bare, "sv_upnp on").unwrap();
    let mut with_set = Settings::default();
    run(&mut with_set, "set sv_upnp on").unwrap();
    assert_eq!(bare.convars, with_set.convars);
    assert_eq!(bare.convars, [("sv_upnp".to_owned(), "on".to_owned())]);
    // Its value is checked as on a set line, and it takes exactly one.
    assert!(!fails("sv_upnp sometimes").is_empty());
    assert!(fails("sv_upnp").contains("sv_upnp takes one value: `set sv_upnp <value>`"));
    // A retired setting is skipped without `set` too, as with it.
    let mut retired = Settings::default();
    run(&mut retired, "character_creator off").unwrap();
    assert!(retired.convars.is_empty());
    // A name that is no setting stays unsupported.
    assert!(fails("sv_lan 1").contains("unsupported directive"));
}

#[test]
fn set_lines_store_variables_and_check_the_servers_own_settings() {
    let mut settings = Settings::default();
    run(&mut settings, "set mysql_connection_string secret").unwrap();
    assert_eq!(
        settings.convars,
        [("mysql_connection_string".to_owned(), "secret".to_owned())]
    );
    assert!(fails(r#"set "two words" x"#).contains("a variable's name is up to 64"));
    assert!(fails("set a").contains("set requires a key and one quoted value"));
    run(&mut settings, "set mysql_connection_string other").unwrap();
    assert_eq!(
        settings.convars,
        [("mysql_connection_string".to_owned(), "other".to_owned())]
    );

    // At most 256 names; setting one already there again is fine at the limit.
    let mut full = Settings::default();
    for n in 0..256 {
        run(&mut full, &format!("set v{n} {n}")).unwrap();
    }
    assert!(
        format!("{:#}", run(&mut full, "set v256 x").unwrap_err())
            .contains("at most 256 variables")
    );
    run(&mut full, "set v0 again").unwrap();
    assert_eq!(full.convars.len(), 256);

    let long = "x".repeat(1024);
    run(&mut settings, &format!("set long {long}")).unwrap();
    assert!(fails(&format!("set long {long}x")).contains("up to 1024 characters"));

    for key in [
        "portal_url",
        "public_game_port",
        "resources_path",
        "require_launcher",
        "accounts_database",
        "script_database",
        "world_database",
        "game_mode",
        "story_host_profiles",
    ] {
        assert!(
            fails(&format!("set {key} x"))
                .contains(&format!("{key} is no longer a server.cfg setting")),
            "{key}"
        );
    }

    let mut key = Settings::default();
    run(&mut key, "set license_key romevi_sk_abc").unwrap();
    assert_eq!(key.license_key.as_deref(), Some("romevi_sk_abc"));
    run(&mut key, r#"set license_key """#).unwrap();
    assert_eq!(key.license_key, None);
    assert!(fails("set license_key nope").contains("license_key must be the key"));
    let longest = format!("romevi_sk_{}", "a".repeat(86));
    run(&mut key, &format!("set license_key {longest}")).unwrap();
    assert!(fails(&format!("set license_key {longest}a")).contains("license_key must be"));

    // The relays' secret is kept like the license key: never a variable, never repeated.
    let mut relayed = Settings::default();
    let secret = "romevi_rs_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
    run(&mut relayed, &format!("set sv_relay_secret \"{secret}\"")).unwrap();
    run(&mut relayed, "set sv_relay \"203.0.113.5:46070\"").unwrap();
    assert_eq!(
        relayed
            .relay_secret
            .as_ref()
            .map(|kept| kept.text().to_string()),
        Some(secret.to_owned())
    );
    assert!(
        relayed
            .convars
            .iter()
            .all(|(name, _)| name != "sv_relay_secret")
    );
    assert!(relayed.convars.iter().any(|(name, _)| name == "sv_relay"));
    assert!(!format!("{relayed:?}").contains(secret));
    let weak = fails("set sv_relay_secret hunter2hunter2");
    assert!(weak.contains("sv_relay_secret must be the secret") && !weak.contains("hunter2"));
    run(&mut relayed, r#"set sv_relay_secret """#).unwrap();
    assert!(relayed.relay_secret.is_none());
    assert!(fails("set sv_relay_direct maybe").contains("sv_relay_direct must be on or off"));

    // The built-in character screen went: its switch loads with a note and sets nothing.
    let mut character = Settings::default();
    for line in ["set character_creator off", "set character_creator on"] {
        run(&mut character, line).unwrap();
    }
    assert!(
        !character
            .convars
            .iter()
            .any(|(name, _)| name == "character_creator")
    );

    // The built-in names over heads went, and the switches whose behaviour is fixed now: each
    // loads with a note and sets nothing.
    let mut fixed = Settings::default();
    for line in [
        "set name_plates on",
        "name_plates off",
        "set map_idle_entry on",
        "set body_poses off",
        "set body_pose_clips off",
        "set character_wheel on",
        "character_wheel on",
        "set telemetry off",
        "telemetry off",
        "set telemetry maybe",
    ] {
        run(&mut fixed, line).unwrap();
    }
    assert!(fixed.convars.is_empty());

    let mut ignored = Settings::default();
    for line in [
        "set master_directory on",
        "set master_directory maybe",
        r#"set launcher_files "files/launcher""#,
        r#"set game_files "files/game""#,
        r#"set directory_endpoint "203.0.113.10:30110""#,
        "set world_population world.json",
        r#"set sv_description "A server""#,
        "set sv_region EU",
        "set sv_icon icon.png",
        r#"sets Discord "discord.gg/x""#,
    ] {
        run(&mut ignored, line).unwrap();
    }
    assert!(ignored.convars.is_empty(), "{:?}", ignored.convars);

    assert!(fails("set voice_radius 0.5").contains("voice radius must be 1 to 100 metres"));
    assert!(fails("set voice_radius nan").contains("voice radius must be 1 to 100 metres"));
    assert!(fails("set voice_radius far").contains("invalid voice radius"));
    assert!(fails("set world_weather abc").contains("invalid weather hash"));
    assert!(fails("set verbosity loud").contains("verbosity is error, warn"));
    let mut world = Settings::default();
    run(&mut world, "set voice_radius 100").unwrap();
    run(&mut world, "set world_weather 669657108").unwrap();
    run(&mut world, r#"set population_crowd " 0.5 ""#).unwrap();
    assert_eq!(world.voice_radius, Some(100.0));
    assert_eq!(world.world_weather, Some(669657108));
    assert_eq!(
        world.convars,
        [("population_crowd".to_owned(), "0.5".to_owned())]
    );
}

#[test]
fn other_directives_check_their_words() {
    let mut settings = Settings::default();
    run(&mut settings, "endpoint_add_udp 0.0.0.0:46060").unwrap();
    assert_eq!(settings.udp, Some("0.0.0.0:46060".parse().unwrap()));
    assert!(fails("endpoint_add_udp nowhere").contains("invalid endpoint address"));
    assert!(fails("endpoint_add_udp").contains(r#"endpoint_add_udp takes one "ip:port""#));
    let error = format!(
        "{:#}",
        run(&mut settings, "endpoint_add_udp 0.0.0.0:1").unwrap_err()
    );
    assert!(
        error.contains("one endpoint_add_udp line at most"),
        "{error}"
    );

    run(
        &mut settings,
        &format!("sv_hostname \"{}\"", "n".repeat(64)),
    )
    .unwrap();
    assert_eq!(settings.hostname.as_deref().map(str::len), Some(64));
    assert!(fails(&format!("sv_hostname \"{}\"", "n".repeat(65))).contains("invalid server name"));
    assert!(fails(r#"sv_hostname """#).contains("invalid server name"));
    assert!(fails("sv_hostname a b").contains("sv_hostname requires one quoted name"));
    assert!(fails("sv_maxclients").contains("sv_maxclients requires a number"));
    assert!(fails("sv_maxclients lots").contains("invalid capacity"));

    run(&mut settings, "add_blocked_name badword").unwrap();
    run(&mut settings, "add_blocked_name other").unwrap();
    assert_eq!(settings.blocked_names, strings(&["badword", "other"]));
    let rule = "add_blocked_name takes one word of up to 20 characters";
    assert!(fails(r#"add_blocked_name "two words""#).contains(rule));
    assert!(fails(&format!("add_blocked_name {}", "w".repeat(21))).contains(rule));
    run(
        &mut settings,
        &format!("add_blocked_name {}", "w".repeat(20)),
    )
    .unwrap();

    assert!(fails("add_ace group.admin").contains("add_ace takes a principal"));
    assert!(fails("sv_lan 1").contains("unsupported directive; see server.cfg.example"));
    assert!(fails("exec").contains("exec requires one relative file"));
    // An empty line does nothing.
    settings
        .directive(&REGISTRY, Path::new("."), &[], &mut Vec::new())
        .unwrap();
}

#[test]
fn the_starter_files_load_as_written() {
    let folder = Scratch::new();
    let written = Settings::initialize(&folder.0).unwrap();
    assert_eq!(
        written,
        [
            folder.0.join("server.cfg"),
            folder.0.join("permissions.cfg")
        ]
    );
    let settings = Settings::load(&folder.0.join("server.cfg"), &REGISTRY).unwrap();
    let root = folder.0.canonicalize().unwrap();
    assert_eq!(settings.hostname.as_deref(), Some("My ROME VI server"));
    assert_eq!(settings.capacity, Some(8));
    assert_eq!(settings.voice_radius, Some(30.0));
    assert_eq!(settings.world_weather, None);
    assert_eq!(settings.license_key, None);
    assert!(settings.starts.is_empty());
    assert_eq!(settings.config_directory, root);
    assert_eq!(settings.resources, root.join("resources"));
    assert_eq!(settings.accounts, root.join("db").join("profiles.redb"));
    assert_eq!(
        settings.script_database,
        root.join("db").join("framework.sqlite")
    );
    assert_eq!(
        settings.world_database,
        root.join("db").join("world.sqlite")
    );
    // Nothing was created by reading.
    assert!(!root.join("db").exists());
}

#[test]
fn files_saved_by_windows_editors_load() {
    let folder = Scratch::new();
    let marked = [
        &[0xEF, 0xBB, 0xBF][..],
        b"sv_hostname \"Caf\xC3\xA9\"\r\nexec permissions.cfg\r\n",
    ]
    .concat();
    let server_cfg = folder.0.join("server.cfg");
    fs::write(&server_cfg, marked).unwrap();
    // Windows PowerShell's `>`: UTF-16 with a byte order mark.
    let mut utf16 = vec![0xFF, 0xFE];
    utf16.extend("ensure core\r\n".encode_utf16().flat_map(u16::to_le_bytes));
    fs::write(folder.0.join("permissions.cfg"), utf16).unwrap();
    let settings = Settings::load(&server_cfg, &REGISTRY).unwrap();
    assert_eq!(settings.hostname.as_deref(), Some("Café"));
    assert_eq!(settings.starts, strings(&["core"]));

    fs::write(folder.0.join("permissions.cfg"), b"# caf\xE9\n").unwrap();
    let error = format!("{:#}", Settings::load(&server_cfg, &REGISTRY).unwrap_err());
    assert!(
        error.contains("permissions.cfg") && error.contains("line 1 is not UTF-8"),
        "{error}"
    );
}

#[test]
fn the_owners_files_are_kept_and_includes_stay_inside_their_folder() {
    let folder = Scratch::new();
    assert_eq!(Settings::initialize(&folder.0).unwrap().len(), 2);
    let own = "sv_hostname \"Owner's server\"\nexec permissions.cfg\nensure core\n";
    let server_cfg = folder.write("server.cfg", own);
    assert!(Settings::initialize(&folder.0).unwrap().is_empty());
    assert_eq!(fs::read_to_string(&server_cfg).unwrap(), own);

    folder.write(
        "permissions.cfg",
        "add_principal identifier.account:3f2a group.admin\r\n\
         add_principal identifier.account:3f2a group.admin\r\n\
         add_ace resource.ox_lib command.add_ace allow\n\
         add_ace resource.ox_lib command.remove_ace allow\n\
         add_ace resource.ox_lib command.add_principal allow\n\
         add_ace resource.ox_lib command.remove_principal allow\n\
         add_ace group.mod command.kick allow\n\
         add_principal group.admin group.mod\n\
         add_ace group.admin command.quit deny\n\
         remove_ace group.admin command.quit deny\n",
    );
    let settings = Settings::load(&server_cfg, &REGISTRY).unwrap();
    assert_eq!(settings.hostname.as_deref(), Some("Owner's server"));
    assert_eq!(settings.starts, strings(&["core"]));
    let account = strings(&["identifier.account:3f2a"]);
    let ox_lib = strings(&["resource.ox_lib"]);
    let permissions = &settings.permissions;
    assert!(permissions.member(&account, "group.admin"));
    assert!(permissions.allowed(&account, "command.quit"));
    assert!(permissions.allowed(&account, "command.kick"));
    assert!(permissions.allowed(&ox_lib, "command.add_principal"));
    assert!(!permissions.allowed(&ox_lib, "command.quit"));

    for bad in [
        "add_principal account:3f2a group.admin",
        "add_ace group.mod command maybe",
        "add_ace group.admin",
    ] {
        folder.write("permissions.cfg", &format!("# admins\n\n{bad}\n"));
        let error = format!("{:#}", Settings::load(&server_cfg, &REGISTRY).unwrap_err());
        // The file and the line at fault are named.
        assert!(error.contains("permissions.cfg:3"), "{error}");
        assert!(error.contains("server.cfg:2"), "{error}");
    }

    let refused = "config include escapes its directory, cycles or exceeds depth 8";
    folder.write("permissions.cfg", "exec server.cfg\n");
    let error = format!("{:#}", Settings::load(&server_cfg, &REGISTRY).unwrap_err());
    assert!(error.contains(refused), "{error}");

    // A file outside server.cfg's folder.
    let inside = folder.0.join("server");
    fs::create_dir_all(&inside).unwrap();
    folder.write("outside.cfg", "ensure outside\n");
    let nested_cfg = inside.join("server.cfg");
    fs::write(&nested_cfg, "exec ../outside.cfg\n").unwrap();
    let error = format!("{:#}", Settings::load(&nested_cfg, &REGISTRY).unwrap_err());
    assert!(error.contains(refused), "{error}");
    fs::write(&nested_cfg, "exec missing.cfg\n").unwrap();
    let error = format!("{:#}", Settings::load(&nested_cfg, &REGISTRY).unwrap_err());
    assert!(error.contains("included config file"), "{error}");

    // Eight files open at once load; nine do not.
    let chain = |files: usize| {
        fs::write(&nested_cfg, "exec c1.cfg\n").unwrap();
        for n in 1..files {
            let next = if n + 1 < files {
                format!("exec c{}.cfg\n", n + 1)
            } else {
                "ensure deepest\n".to_owned()
            };
            fs::write(inside.join(format!("c{n}.cfg")), next).unwrap();
        }
        Settings::load(&nested_cfg, &REGISTRY)
    };
    assert_eq!(chain(8).unwrap().starts, strings(&["deepest"]));
    let error = format!("{:#}", chain(9).unwrap_err());
    assert!(error.contains(refused), "{error}");

    // The same file twice in a row is fine.
    fs::write(inside.join("twice.cfg"), "ensure twice\n").unwrap();
    fs::write(&nested_cfg, "exec twice.cfg\nexec twice.cfg\n").unwrap();
    assert_eq!(
        Settings::load(&nested_cfg, &REGISTRY).unwrap().starts,
        strings(&["twice"])
    );

    // Size: 64 KiB at most.
    let mut big = "# padding\n".repeat(6554);
    big.truncate(65537);
    assert_eq!(big.len(), 65537);
    fs::write(&nested_cfg, &big).unwrap();
    let error = format!("{:#}", Settings::load(&nested_cfg, &REGISTRY).unwrap_err());
    assert!(error.contains("config file exceeds 64 KiB"), "{error}");
    big.truncate(65536);
    fs::write(&nested_cfg, &big).unwrap();
    Settings::load(&nested_cfg, &REGISTRY).unwrap();
}

#[test]
fn the_listen_address_is_udp_and_an_old_tcp_line_still_starts_the_server() {
    let root = Path::new(".");
    let settings = |lines: &[[&str; 2]]| {
        let mut settings = Settings::default();
        for line in lines {
            let line: Vec<String> = line.iter().map(|w| w.to_string()).collect();
            settings
                .directive(&REGISTRY, root, &line, &mut Vec::new())
                .unwrap();
        }
        settings.listen()
    };
    let address = |text: &str| text.parse::<SocketAddr>().unwrap();
    // Neither: the default, quietly.
    assert_eq!(
        settings(&[]),
        (address(romevi_session::DEFAULT_ADDRESS), None)
    );
    // UDP only: that, quietly.
    assert_eq!(
        settings(&[["endpoint_add_udp", "0.0.0.0:46060"]]),
        (address("0.0.0.0:46060"), None)
    );
    // TCP only (an older file): its address, on UDP, with a word to rename the line.
    let (listen, warning) = settings(&[["endpoint_add_tcp", "0.0.0.0:30120"]]);
    assert_eq!(listen, address("0.0.0.0:30120"));
    assert!(
        warning.as_deref().is_some_and(|w| w
            .contains("endpoint_add_tcp is now endpoint_add_udp: listening on UDP 0.0.0.0:30120")),
        "{warning:?}"
    );
    // Both, the same: UDP, quietly; different: UDP, and the TCP line is said to be ignored.
    assert_eq!(
        settings(&[
            ["endpoint_add_tcp", "0.0.0.0:46060"],
            ["endpoint_add_udp", "0.0.0.0:46060"]
        ]),
        (address("0.0.0.0:46060"), None)
    );
    let (listen, warning) = settings(&[
        ["endpoint_add_udp", "0.0.0.0:46060"],
        ["endpoint_add_tcp", "0.0.0.0:30120"],
    ]);
    assert_eq!(listen, address("0.0.0.0:46060"));
    assert!(
        warning.as_deref().is_some_and(|w| w.contains("is ignored")),
        "{warning:?}"
    );
    // One line of each at most.
    let mut twice = Settings::default();
    let line = ["endpoint_add_udp".to_owned(), "0.0.0.0:1".to_owned()];
    twice
        .directive(&REGISTRY, root, &line, &mut Vec::new())
        .unwrap();
    assert!(
        twice
            .directive(&REGISTRY, root, &line, &mut Vec::new())
            .is_err()
    );
}
#[test]
fn every_shared_world_setting_is_a_server_cfg_line_and_bad_values_fail() {
    let mut random = [0; 8];
    getrandom::fill(&mut random).unwrap();
    let root = std::env::temp_dir().join(format!("romevi-cfg-{}", u64::from_le_bytes(random)));
    std::fs::create_dir_all(&root).unwrap();
    let good = [
        ("population_crowd", "0.5"),
        ("population_traffic", "1.5"),
        ("vehicle_fuel_use", "0.5"),
        ("hit_rewind_ms", "250"),
        ("shot_check", "refuse"),
        ("weapons_from_game", "off"),
        ("player_health_check", "refuse"),
        ("player_max_health", "250"),
        ("health_regen_from_game", "2.5"),
        ("visibility", "off"),
        ("visibility_lookahead_ms", "500"),
        ("visibility_margin", "2.5"),
        ("visibility_hold_ms", "3000"),
        ("visibility_near", "15"),
        ("visibility_rays", "1200"),
        ("hit_cover", "refuse"),
        ("blast_claim_check", "refuse"),
        ("blast_claim_reach", "300"),
        ("blast_claims_per_minute", "0"),
        ("vehicle_abandon_seconds", "0"),
        ("ped_dead_remove_seconds", "90"),
        ("entity_report_check", "refuse"),
        ("vehicle_repair_from_game", "off"),
        ("silent_travel_check", "off"),
        ("map_object_reset_seconds", "600"),
        ("routing_bucket_idle_seconds", "600"),
        ("weather_change_seconds", "30"),
        ("resources_set_weather_time", "on"),
        ("resource_entity_limit", "512"),
        ("resource_ped_limit", "64"),
        ("street_cell_peds", "10"),
        ("street_cell_vehicles", "6"),
        ("street_cell_parked", "12"),
        ("street_player_peds", "40"),
        ("street_player_vehicles", "24"),
        ("street_player_parked", "48"),
        ("unknown_model_check", "refuse"),
        ("known_model_players", "5"),
        ("map_revealed", "off"),
        ("gun_shops", "off"),
        ("clothing_shops", "on"),
        ("barbers", "off"),
        ("tattoo_shops", "on"),
        ("pawn_shops", "off"),
        ("jewelry_stores", "on"),
        ("convenience_stores", "off"),
        ("liquor_stores", "on"),
        ("restaurants", "off"),
        ("bars", "on"),
        ("mod_shops", "off"),
        ("pay_and_spray", "on"),
        ("car_washes", "off"),
        ("gas_stations", "on"),
        ("clubs", "off"),
        ("banks", "on"),
        ("atms", "off"),
        ("safehouses", "on"),
        ("garages", "off"),
        ("real_estate", "on"),
        ("activities", "off"),
        ("world_events", "on"),
        ("phone", "off"),
        ("phone_camera", "off"),
        ("weapon_wheel", "off"),
        ("emote_wheel", "off"),
        ("stunt_jumps", "off"),
        ("collectibles", "off"),
        ("photo_ops", "off"),
        ("police_incidents", "off"),
        ("police", "on"),
        ("robberies", "on"),
        ("money_hud", "off"),
        ("health_hud", "off"),
        ("stamina", "off"),
        ("rentals", "off"),
        ("trunk_loot", "off"),
        ("body_loot", "off"),
        ("weapon_drops", "off"),
        ("personal_vehicles", "off"),
        ("vehicle_call_prompt", "off"),
        ("trunk_prompt", "off"),
        ("rob_prompt", "off"),
        ("loot_prompt", "off"),
        ("pickup_prompt", "off"),
        ("seat_rest_prompt", "off"),
        ("order_food_prompt", "off"),
        ("tip_prompt", "off"),
        ("lift_prompt", "off"),
        ("hold_hands_prompt", "off"),
        ("restrain_prompt", "off"),
        ("talk_prompt", "off"),
        ("hail_prompt", "off"),
        ("pick_lock_prompt", "off"),
        ("clone_key_prompt", "off"),
        ("revive_prompt", "off"),
        ("surrender_prompt", "off"),
        ("hand_over_weapon_prompt", "off"),
        ("photo_studio_prompt", "off"),
        ("security_system_prompt", "off"),
        ("wasted_screen", "off"),
        ("combat_roll", "on"),
        ("unlock_weapons", "off"),
        ("unlock_weapon_attachments", "off"),
        ("unlock_weapon_skins", "off"),
        ("unlock_vehicle_parts", "off"),
        ("unlock_vehicle_liveries", "off"),
        ("unlock_vehicle_wheels", "off"),
        ("unlock_vehicle_paints", "off"),
        ("unlock_clothing", "off"),
        ("unlock_hair", "off"),
        ("unlock_makeup", "off"),
        ("unlock_tattoos", "off"),
        ("unlock_radio", "off"),
        ("reduced_vehicle_damage", "on"),
        ("game_hud", "off"),
        ("minimap", "off"),
        ("death_system", "off"),
        ("death_filter", "off"),
        ("minimap_auto_hide", "off"),
        ("story_door_locks", "on"),
        ("talking_faces", "off"),
        ("death_respawn_ms", "2500"),
        ("death_respawn_points", "1 2 3 90, 4 5 6"),
        ("radio_station_url", "https://radio.example.com/live.ogg"),
        ("radio_station_name", "Night Drive"),
        ("money_start_cash", "500"),
        ("money_start_bank", "2147483647"),
        ("money_from_game", "off"),
        ("money_enabled", "off"),
        ("interaction_limit", "4096"),
        ("interaction_resource_limit", "100"),
        ("pause_page_limit", "128"),
        ("pause_page_resource_limit", "32"),
        ("phone_contacts", "off"),
        ("phone_app_messages", "off"),
        ("phone_app_vehicles", "on"),
        ("phone_app_taxi", "off"),
        ("phone_app_camera", "on"),
        ("phone_app_payments", "off"),
        ("phone_app_fitness", "on"),
        ("phone_app_gallery", "off"),
        ("phone_app_photos", "on"),
        ("phone_app_news", "off"),
        ("phone_app_weather", "on"),
        ("phone_app_realestate", "off"),
        ("phone_app_video", "on"),
        ("phone_app_settings", "off"),
        ("packet_budget_check", "refuse"),
    ];
    assert_eq!(
        good.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
        crate::world::SETTINGS
            .iter()
            .filter(|setting| setting.variable)
            .map(|setting| setting.name)
            .collect::<Vec<_>>(),
        "every setting is tried"
    );
    let mut text = "sv_maxclients 64\n".to_owned();
    for (key, value) in good {
        text.push_str(&format!("set {key} \"{value}\"\n"));
    }
    std::fs::write(root.join("server.cfg"), &text).unwrap();
    let settings = Settings::load(&root.join("server.cfg"), &REGISTRY).unwrap();
    assert_eq!(settings.capacity, Some(64));
    for (key, value) in good {
        assert!(
            settings.convars.iter().any(|(k, v)| k == key && v == value),
            "{key}"
        );
    }
    for (key, value) in [
        ("population_crowd", "2"),
        ("population_traffic", "lots"),
        ("vehicle_fuel_use", "11"),
        ("hit_rewind_ms", "1001"),
        ("shot_check", "on"),
        ("weapons_from_game", "refuse"),
        ("player_health_check", ""),
        ("player_max_health", "0"),
        ("health_regen_from_game", "101"),
        ("visibility", "maybe"),
        ("visibility_lookahead_ms", "2001"),
        ("visibility_margin", "11"),
        ("visibility_rays", "49"),
        ("blast_claim_check", "on"),
        ("blast_claim_reach", "1501"),
        ("blast_claims_per_minute", "1201"),
        ("vehicle_abandon_seconds", "-1"),
        ("ped_dead_remove_seconds", "1.5"),
        ("map_object_reset_seconds", "604801"),
        ("entity_report_check", "always"),
        ("vehicle_repair_from_game", "refuse"),
        ("silent_travel_check", "on"),
        ("routing_bucket_idle_seconds", "604801"),
        ("resources_set_weather_time", "maybe"),
        ("resource_entity_limit", "5000"),
        ("resource_ped_limit", "x"),
        ("street_cell_peds", "65"),
        ("street_cell_vehicles", "-3"),
        ("street_cell_parked", "65"),
        ("street_player_peds", "257"),
        ("street_player_vehicles", ""),
        ("street_player_parked", "-1"),
        ("unknown_model_check", "maybe"),
        ("known_model_players", "17"),
        ("map_revealed", "sometimes"),
        ("atms", ""),
        ("money_start_cash", "2147483648"),
        ("money_start_bank", "-1"),
        ("money_from_game", "sometimes"),
        ("interaction_limit", "65537"),
        ("interaction_resource_limit", "-1"),
        ("pause_page_limit", "4097"),
        ("pause_page_resource_limit", "-1"),
        ("packet_budget_check", "on"),
    ] {
        std::fs::write(root.join("server.cfg"), format!("set {key} \"{value}\"\n")).unwrap();
        let error = format!(
            "{:#}",
            Settings::load(&root.join("server.cfg"), &REGISTRY).unwrap_err()
        );
        assert!(error.contains(&format!("{key} must be")), "{error}");
    }
    // Resources set the main world's weather and time only when the owner says so.
    let main_sky = REGISTRY
        .settings()
        .find(|setting| setting.name == "resources_set_weather_time")
        .unwrap();
    assert_eq!(main_sky.default, Value::Switch(false));
    assert!(main_sky.when == crate::config::When::Live);
    std::fs::write(
        root.join("server.cfg"),
        "set resources_set_weather_time maybe\n",
    )
    .unwrap();
    let error = format!(
        "{:#}",
        Settings::load(&root.join("server.cfg"), &REGISTRY).unwrap_err()
    );
    assert!(error.contains("must be on or off"), "{error}");
    for bad in ["sv_maxclients 0", "sv_maxclients 2049"] {
        std::fs::write(root.join("server.cfg"), bad).unwrap();
        let error = format!(
            "{:#}",
            Settings::load(&root.join("server.cfg"), &REGISTRY).unwrap_err()
        );
        assert!(error.contains("sv_maxclients must be 1 to 2048"), "{error}");
    }
    // A server for one player, and the most a server seats.
    for (line, slots) in [("sv_maxclients 1", 1), ("sv_maxclients 2048", 2048)] {
        std::fs::write(root.join("server.cfg"), line).unwrap();
        let settings = Settings::load(&root.join("server.cfg"), &REGISTRY).unwrap();
        assert_eq!(settings.capacity, Some(slots), "{line}");
    }
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn every_server_cfg_command_of_the_registry_is_read_and_names_are_unique() {
    use crate::config::When;
    use std::collections::BTreeSet;
    for command in REGISTRY.commands().filter(|c| c.when != When::Console) {
        let mut settings = Settings::default();
        if let Err(error) = run(&mut settings, command.name) {
            let error = format!("{error:#}");
            assert!(!error.contains("is not read"), "{}: {error}", command.name);
            assert!(!error.contains("unsupported"), "{}: {error}", command.name);
        }
    }
    let mut commands = BTreeSet::new();
    for command in REGISTRY.commands() {
        assert!(commands.insert(command.name), "{} twice", command.name);
    }
    let mut settings = BTreeSet::new();
    for setting in REGISTRY.settings() {
        assert!(settings.insert(setting.name), "{} twice", setting.name);
        assert!(
            setting.owner.starts_with("romevi_server::"),
            "{}",
            setting.name
        );
    }
    for retired in super::retired::SETTINGS {
        assert!(
            !settings.contains(retired.name),
            "{} is retired",
            retired.name
        );
    }
}
