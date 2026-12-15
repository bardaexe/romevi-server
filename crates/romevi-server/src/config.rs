// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Deliberately supported server.cfg directives; never executes a shell or Lua.
use anyhow::{Context, bail};
use romevi_session::resource;
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
};
mod tokenize;
mod values;
pub(crate) use tokenize::words;
#[cfg(test)]
pub(crate) use values::world_setting;
pub(crate) use values::{Takes, WORLD_SETTINGS, check_world_setting, switch};
#[derive(Debug, Default)]
pub struct Settings {
    pub hostname: Option<String>,
    /// `endpoint_add_tcp`: read as the UDP address when there is no `endpoint_add_udp` line
    /// (older files); see [`Settings::listen`].
    pub tcp: Option<SocketAddr>,
    /// `endpoint_add_udp`: the address the server listens on.
    pub udp: Option<SocketAddr>,
    pub capacity: Option<usize>,
    /// The folder server.cfg is in: where `exec` finds files, on the console too.
    pub config_directory: PathBuf,
    /// The `resources` folder beside server.cfg; not configurable.
    pub resources: PathBuf,
    pub starts: Vec<String>,
    /// The databases, in the `db` folder beside server.cfg; not configurable.
    /// Player profiles, sign-in keys and bans (the server's).
    pub accounts: PathBuf,
    /// What Lua resources save (theirs).
    pub script_database: PathBuf,
    /// The shared world: its clock, weather and entities (the server's).
    pub world_database: PathBuf,
    pub world_weather: Option<u32>,
    pub voice_radius: Option<f32>,
    /// More words player names may not contain (`add_blocked_name`), beside the defaults.
    pub blocked_names: Vec<String>,
    /// From the portal (Servers → your server); never logged.
    pub license_key: Option<String>,
    /// Who may do what: `add_ace`, `remove_ace`, `add_principal` and `remove_principal`
    /// lines, in order (usually in permissions.cfg). The server's owner is always an admin and
    /// needs no line.
    pub permissions: romevi_script::ace::Permissions,
    /// Any other `set name "value"`: variables resources read with `Server.GetSetting`.
    pub convars: Vec<(String, String)>,
}
impl Settings {
    /// Create starter files without ever replacing an owner's configuration.
    pub fn initialize(directory: &Path) -> anyhow::Result<Vec<PathBuf>> {
        use std::io::Write;
        std::fs::create_dir_all(directory)?;
        let mut written = Vec::new();
        for (name, text) in [
            ("server.cfg", include_str!("../../../server.cfg.example")),
            (
                "permissions.cfg",
                include_str!("../../../permissions.cfg.example"),
            ),
        ] {
            let path = directory.join(name);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    file.write_all(text.as_bytes())?;
                    written.push(path);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(written)
    }
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let path = path.canonicalize().context("server.cfg")?;
        let root = path.parent().context("server.cfg directory")?;
        let mut settings = Self::default();
        settings.file(root, &path, &mut Vec::new())?;
        settings.config_directory = root.to_path_buf();
        settings.resources = root.join("resources");
        let db = root.join("db");
        settings.accounts = db.join("profiles.redb");
        settings.script_database = db.join("framework.sqlite");
        settings.world_database = db.join("world.sqlite");
        Ok(settings)
    }
    fn file(&mut self, root: &Path, path: &Path, stack: &mut Vec<PathBuf>) -> anyhow::Result<()> {
        let path = path.canonicalize().context("included config file")?;
        if !path.starts_with(root) || stack.len() >= 8 || stack.contains(&path) {
            bail!("config include escapes its directory, cycles or exceeds depth 8");
        }
        if std::fs::metadata(&path)?.len() > 65536 {
            bail!("config file exceeds 64 KiB");
        }
        stack.push(path.clone());
        let text = std::fs::read_to_string(&path)?;
        for (index, line) in text.lines().enumerate() {
            let args = words(line).with_context(|| format!("{}:{}", path.display(), index + 1))?;
            if args.is_empty() {
                continue;
            }
            self.directive(root, &args, stack).with_context(|| {
                format!("{}:{} directive {}", path.display(), index + 1, args[0])
            })?;
        }
        stack.pop();
        Ok(())
    }
    fn directive(
        &mut self,
        root: &Path,
        args: &[String],
        stack: &mut Vec<PathBuf>,
    ) -> anyhow::Result<()> {
        let [command, tail @ ..] = args else {
            return Ok(());
        };
        match command.as_str() {
            "exec" => {
                let [file] = tail else {
                    bail!("exec requires one relative file");
                };
                self.file(root, &root.join(file), stack)?;
            }
            "ensure" | "start" => {
                let [name] = tail else {
                    bail!("{command} takes one resource name (its folder's name) or a [category]");
                };
                if !crate::resources::is_category(name) {
                    resource::check_name(name)?;
                }
                if !self.starts.contains(name) {
                    if self.starts.len() >= resource::MAX_RESOURCES {
                        bail!("resource limit exceeded");
                    }
                    self.starts.push(name.clone());
                }
            }
            "add_ace" | "remove_ace" | "add_principal" | "remove_principal" => {
                let line = args.join(" ");
                let change = romevi_script::ace::Change::parse(&line)
                    .context("not a permission command")?
                    .map_err(anyhow::Error::msg)?;
                // Saying the same thing twice, or removing what is not there, is not fatal.
                if let Err(why) = self.permissions.apply(&change) {
                    warn!("setting", "server.cfg: {line}: {why}");
                }
            }
            "endpoint_add_tcp" => {
                let [value] = tail else {
                    bail!("endpoint_add_tcp takes one \"ip:port\"");
                };
                if self.tcp.is_some() {
                    bail!("one endpoint_add_tcp line at most (the server listens on one address)");
                }
                self.tcp = Some(value.parse().context("invalid endpoint address")?);
            }
            "sv_hostname" => {
                let [value] = tail else {
                    bail!("sv_hostname requires one quoted name");
                };
                if value.is_empty()
                    || value.chars().count() > 64
                    || value.chars().any(char::is_control)
                {
                    bail!("invalid server name");
                }
                self.hostname = Some(value.clone());
            }
            "sv_maxclients" => {
                let [value] = tail else {
                    bail!("sv_maxclients requires a number");
                };
                let n = value.parse().context("invalid capacity")?;
                if !(2..=romevi_session::PLAYER_CEILING).contains(&n) {
                    bail!(
                        "sv_maxclients must be 2 to {}",
                        romevi_session::PLAYER_CEILING
                    );
                }
                self.capacity = Some(n);
            }
            "set" => {
                let [key, value] = tail else {
                    bail!("set requires a key and one quoted value");
                };
                self.setting(key, value)?;
            }
            // Page details were set here once; the page is now set in the portal.
            "sets" => moved_to_portal("sets"),
            "endpoint_add_udp" => {
                let [value] = tail else {
                    bail!("endpoint_add_udp takes one \"ip:port\"");
                };
                if self.udp.is_some() {
                    bail!("one endpoint_add_udp line at most (the server listens on one address)");
                }
                self.udp = Some(value.parse().context("invalid endpoint address")?);
            }
            "add_blocked_name" => {
                let [word] = tail else {
                    bail!("add_blocked_name takes one word");
                };
                let word = word.trim();
                if word.is_empty()
                    || word.chars().count() > crate::names::MAX_LEN
                    || word.chars().any(|c| c.is_control() || c.is_whitespace())
                {
                    bail!(
                        "add_blocked_name takes one word of up to {} characters",
                        crate::names::MAX_LEN
                    );
                }
                if self.blocked_names.len() >= 4096 {
                    bail!("at most 4096 blocked names");
                }
                self.blocked_names.push(word.to_owned());
            }
            _ => bail!("unsupported directive; see server.cfg.example"),
        }
        Ok(())
    }
}
impl Settings {
    /// The UDP address the server listens on, and a warning for the owner if the file says it
    /// the old way: `endpoint_add_udp`; else `endpoint_add_tcp`'s address (older files), with a
    /// warning to rename the line; else [`romevi_session::DEFAULT_ADDRESS`]. When both lines
    /// are there, UDP's wins, and a different TCP address is said to be ignored.
    pub fn listen(&self) -> (SocketAddr, Option<String>) {
        match (self.udp, self.tcp) {
            (Some(udp), Some(tcp)) if tcp != udp => (
                udp,
                Some(format!(
                    "server.cfg: endpoint_add_tcp \"{tcp}\" is ignored; the server listens on UDP {udp} (endpoint_add_udp) only"
                )),
            ),
            (Some(udp), _) => (udp, None),
            (None, Some(tcp)) => (
                tcp,
                Some(format!(
                    "server.cfg: endpoint_add_tcp is now endpoint_add_udp: listening on UDP {tcp}; rename the line, and make sure UDP port {} is open",
                    tcp.port()
                )),
            ),
            (None, None) => (
                romevi_session::DEFAULT_ADDRESS
                    .parse()
                    .expect("the default address parses"),
                None,
            ),
        }
    }
}

/// A server page setting from an older server.cfg: the page is set in the portal now (Manage
/// servers), so the line is skipped with a note instead of stopping the server.
fn moved_to_portal(what: &str) {
    warn!(
        "setting",
        "server.cfg: {what} is ignored; set the server's page in the portal under Manage servers"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quoted_names_comments_and_windows_paths_are_preserved() {
        assert_eq!(
            words("sv_hostname \"Leonida #1 // RP\" # comment").unwrap(),
            ["sv_hostname", "Leonida #1 // RP"]
        );
        assert_eq!(
            words("set world_population \"D:\\Server\\world.json\"").unwrap()[2],
            "D:\\Server\\world.json"
        );
        assert!(words("ensure core; ensure other").is_err());
    }
    #[test]
    fn cfg_resource_order_is_deduplicated_and_unknown_directives_fail() {
        let mut settings = Settings::default();
        let root = Path::new(".");
        let mut stack = Vec::new();
        for name in ["base", "core", "base", "[gameplay]", "[my scripts]"] {
            settings
                .directive(root, &["ensure".into(), name.into()], &mut stack)
                .unwrap();
        }
        assert_eq!(
            settings.starts,
            ["base", "core", "[gameplay]", "[my scripts]"]
        );
        let error = settings
            .directive(root, &["ensure".into(), "PolyZone".into()], &mut stack)
            .unwrap_err()
            .to_string();
        assert!(error.contains("has capital letters"), "{error}");
        assert!(
            settings
                .directive(root, &["ensure".into(), "[a/b]".into()], &mut stack)
                .is_err()
        );
        // Any other setting is a variable resources read with Server.GetSetting.
        settings
            .directive(
                root,
                &[
                    "set".into(),
                    "mysql_connection_string".into(),
                    "secret".into(),
                ],
                &mut stack,
            )
            .unwrap();
        assert_eq!(
            settings.convars,
            [("mysql_connection_string".to_owned(), "secret".to_owned())]
        );
        assert!(
            settings
                .directive(
                    root,
                    &["set".into(), "two words".into(), "x".into()],
                    &mut stack
                )
                .is_err()
        );
        settings
            .directive(
                root,
                &["endpoint_add_udp".into(), "0.0.0.0:46060".into()],
                &mut stack,
            )
            .unwrap();
        assert_eq!(settings.udp, Some("0.0.0.0:46060".parse().unwrap()));
        // Portal, port forwarding, folders and databases are not server.cfg settings.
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
                settings
                    .directive(root, &["set".into(), key.into(), "1".into()], &mut stack)
                    .is_err()
            );
        }
        settings
            .directive(
                root,
                &["set".into(), "license_key".into(), "".into()],
                &mut stack,
            )
            .unwrap();
        assert!(settings.license_key.is_none());
        // The central host's settings left (the portal does it): a line for one, whatever its
        // value, is skipped with a warning and the server still starts.
        for line in [
            ["set", "master_directory", "on"],
            ["set", "master_directory", "maybe"],
            ["set", "launcher_files", "releases/launcher"],
            ["set", "game_files", "../elsewhere"],
            ["set", "launcher_files", ""],
        ] {
            let line: Vec<String> = line.iter().map(|w| w.to_string()).collect();
            settings.directive(root, &line, &mut stack).unwrap();
        }
        assert!(
            !settings
                .convars
                .iter()
                .any(|(k, _)| k.ends_with("_files") || k == "master_directory")
        );
        for word in ["badword", "other"] {
            settings
                .directive(root, &["add_blocked_name".into(), word.into()], &mut stack)
                .unwrap();
        }
        assert_eq!(settings.blocked_names, ["badword", "other"]);
        assert!(
            settings
                .directive(
                    root,
                    &["add_blocked_name".into(), "two words".into()],
                    &mut stack
                )
                .is_err()
        );
        // The server's page is set in the portal: older page lines are skipped, not fatal.
        for line in [
            ["set", "sv_description", "Cruise Leonida."],
            ["set", "sv_region", "DE"],
            ["set", "sv_icon", "page/icon.png"],
            ["sets", "Discord", "https://discord.gg/x"],
        ] {
            let line: Vec<String> = line.iter().map(|w| w.to_string()).collect();
            settings.directive(root, &line, &mut stack).unwrap();
        }
    }
    #[test]
    fn the_listen_address_is_udp_and_an_old_tcp_line_still_starts_the_server() {
        let root = Path::new(".");
        let settings = |lines: &[[&str; 2]]| {
            let mut settings = Settings::default();
            for line in lines {
                let line: Vec<String> = line.iter().map(|w| w.to_string()).collect();
                settings.directive(root, &line, &mut Vec::new()).unwrap();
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
            warning.as_deref().is_some_and(|w| w.contains(
                "endpoint_add_tcp is now endpoint_add_udp: listening on UDP 0.0.0.0:30120"
            )),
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
        twice.directive(root, &line, &mut Vec::new()).unwrap();
        assert!(twice.directive(root, &line, &mut Vec::new()).is_err());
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
            ("telemetry", "off"),
            ("hit_rewind_ms", "250"),
            ("vehicle_abandon_seconds", "0"),
            ("ped_dead_remove_seconds", "90"),
            ("routing_bucket_idle_seconds", "600"),
            ("resource_entity_limit", "512"),
            ("resource_ped_limit", "64"),
            ("street_cell_peds", "10"),
            ("street_cell_vehicles", "6"),
            ("street_player_peds", "40"),
            ("street_player_vehicles", "24"),
            ("map_revealed", "off"),
            ("map_idle_entry", "on"),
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
            ("money_start_cash", "500"),
            ("money_start_bank", "2147483647"),
            ("money_from_game", "off"),
            ("interaction_limit", "4096"),
            ("interaction_resource_limit", "100"),
        ];
        assert_eq!(
            good.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
            WORLD_SETTINGS.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
            "every setting is tried"
        );
        let mut text = "sv_maxclients 64\n".to_owned();
        for (key, value) in good {
            text.push_str(&format!("set {key} \"{value}\"\n"));
        }
        std::fs::write(root.join("server.cfg"), &text).unwrap();
        let settings = Settings::load(&root.join("server.cfg")).unwrap();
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
            ("telemetry", "maybe"),
            ("hit_rewind_ms", "1001"),
            ("vehicle_abandon_seconds", "-1"),
            ("ped_dead_remove_seconds", "1.5"),
            ("routing_bucket_idle_seconds", "604801"),
            ("resource_entity_limit", "5000"),
            ("resource_ped_limit", "x"),
            ("street_cell_peds", "65"),
            ("street_cell_vehicles", "-3"),
            ("street_player_peds", "257"),
            ("street_player_vehicles", ""),
            ("map_revealed", "sometimes"),
            ("atms", ""),
            ("money_start_cash", "2147483648"),
            ("money_start_bank", "-1"),
            ("money_from_game", "sometimes"),
            ("interaction_limit", "65537"),
            ("interaction_resource_limit", "-1"),
        ] {
            std::fs::write(root.join("server.cfg"), format!("set {key} \"{value}\"\n")).unwrap();
            let error = format!(
                "{:#}",
                Settings::load(&root.join("server.cfg")).unwrap_err()
            );
            assert!(error.contains(&format!("{key} must be")), "{error}");
        }
        for bad in ["sv_maxclients 1", "sv_maxclients 129"] {
            std::fs::write(root.join("server.cfg"), bad).unwrap();
            let error = format!(
                "{:#}",
                Settings::load(&root.join("server.cfg")).unwrap_err()
            );
            assert!(error.contains("sv_maxclients must be 2 to 128"), "{error}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn the_starter_server_cfg_loads_with_the_defaults() {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let root = std::env::temp_dir().join(format!("romevi-cfg-{}", u64::from_le_bytes(random)));
        Settings::initialize(&root).unwrap();
        let settings = Settings::load(&root.join("server.cfg")).unwrap();
        assert_eq!(settings.hostname.as_deref(), Some("My ROME VI server"));
        assert_eq!(settings.capacity, Some(8));
        assert_eq!(settings.voice_radius, Some(30.0));
        assert_eq!(settings.world_weather, None);
        assert!(settings.starts.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn initialization_preserves_owner_files_and_include_cycles_fail() {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let root = std::env::temp_dir().join(format!("romevi-cfg-{}", u64::from_le_bytes(random)));
        assert_eq!(Settings::initialize(&root).unwrap().len(), 2);
        std::fs::write(
            root.join("server.cfg"),
            "sv_hostname \"Owner's server\"\nexec permissions.cfg\nensure core\n",
        )
        .unwrap();
        assert!(Settings::initialize(&root).unwrap().is_empty());
        let settings = Settings::load(&root.join("server.cfg")).unwrap();
        assert_eq!(settings.hostname.as_deref(), Some("Owner's server"));
        assert_eq!(settings.starts, ["core"]);
        std::fs::write(
            root.join("permissions.cfg"),
            "add_principal identifier.account:3f2a-77 group.admin\n\
             add_principal identifier.account:3f2a-77 group.admin\n\
             add_ace resource.ox_lib command.add_ace allow\n\
             add_ace resource.ox_lib command.remove_ace allow\n\
             add_ace resource.ox_lib command.add_principal allow\n\
             add_ace resource.ox_lib command.remove_principal allow\n\
             add_ace group.mod command.kick allow\n\
             add_principal group.admin group.mod\n\
             add_ace group.admin command.quit deny\n\
             remove_ace group.admin command.quit deny\n",
        )
        .unwrap();
        let permissions = Settings::load(&root.join("server.cfg"))
            .unwrap()
            .permissions;
        let principals = ["identifier.account:3f2a-77".to_owned()];
        assert!(permissions.member(&principals, "group.admin"));
        assert!(permissions.allowed(&principals, "command.quit"));
        assert!(permissions.allowed(&["resource.ox_lib".to_owned()], "command.add_principal"));
        assert!(!permissions.allowed(&["resource.ox_lib".to_owned()], "command.quit"));
        for bad in [
            "add_principal account:3f2a group.admin",
            "add_ace group.admin command maybe",
            "add_ace group.admin",
        ] {
            std::fs::write(root.join("permissions.cfg"), format!("{bad}\n")).unwrap();
            assert!(Settings::load(&root.join("server.cfg")).is_err(), "{bad}");
        }
        std::fs::write(root.join("permissions.cfg"), "exec server.cfg\n").unwrap();
        assert!(Settings::load(&root.join("server.cfg")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
