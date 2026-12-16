// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reading server.cfg: the server's whole configuration, one directive a line.
//!
//! Only the directives listed in the reader below are understood; anything else stops the start
//! with the file and line at fault. Lines are data: nothing here runs a shell, a program or Lua.
//! `exec` pulls in another file of the same folder (permissions.cfg, for one), within limits on
//! nesting and size.
use anyhow::{Context, bail};
use romevi_session::resource;
use std::{
    fs,
    io::{ErrorKind, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
};
mod tokenize;
mod values;
pub(crate) use tokenize::words;
#[cfg(test)]
pub(crate) use values::world_setting;
pub(crate) use values::{Takes, WORLD_SETTINGS, check_world_setting, switch};

/// The starter files `romevi-server init` writes, built into the program.
const STARTERS: [(&str, &str); 2] = [
    ("server.cfg", include_str!("../../../server.cfg.example")),
    (
        "permissions.cfg",
        include_str!("../../../permissions.cfg.example"),
    ),
];
/// Files open at once: server.cfg and seven nested `exec`s.
const MAX_DEPTH: usize = 8;
/// The largest file read, in bytes.
const MAX_FILE: u64 = 64 * 1024;
/// The most `add_blocked_name` words.
const MAX_BLOCKED_NAMES: usize = 4096;
/// The longest server name, in characters.
const MAX_HOSTNAME: usize = 64;

/// What server.cfg (and the files it runs) set up. Plain data: the program applies it.
#[derive(Debug, Default)]
pub struct Settings {
    /// `sv_hostname`: the server's name for its owner (the list's page is set on the portal).
    pub hostname: Option<String>,
    /// `endpoint_add_tcp`: the listen line's old name, used when there is no UDP line.
    pub tcp: Option<SocketAddr>,
    /// `endpoint_add_udp`: the address the server listens on.
    pub udp: Option<SocketAddr>,
    /// `sv_maxclients`: the player slots asked for.
    pub capacity: Option<usize>,
    /// The folder server.cfg is in (canonical); the console's `exec` reads files there.
    pub config_directory: PathBuf,
    /// `resources` in that folder.
    pub resources: PathBuf,
    /// `ensure`/`start`: resources and `[category]` names to start, in order, each once.
    pub starts: Vec<String>,
    /// `db/profiles.redb`: profiles, sign-in keys, bans and the server key.
    pub accounts: PathBuf,
    /// `db/framework.sqlite`: what resources save.
    pub script_database: PathBuf,
    /// `db/world.sqlite`: the shared world and its money.
    pub world_database: PathBuf,
    /// `set world_weather`: the weather hash at start.
    pub world_weather: Option<u32>,
    /// `set voice_radius`: how far voices carry, in metres; none turns voice off.
    pub voice_radius: Option<f32>,
    /// `add_blocked_name`: words player names may not contain, besides the default list.
    pub blocked_names: Vec<String>,
    /// `set license_key`: the portal's key for this server. Never logged.
    pub license_key: Option<String>,
    /// `add_ace`, `remove_ace`, `add_principal`, `remove_principal`, in file order.
    pub permissions: romevi_script::ace::Permissions,
    /// Every other `set`: variables for resources and the shared world's settings.
    pub convars: Vec<(String, String)>,
}

impl Settings {
    /// First run: writes server.cfg and permissions.cfg into `directory` (made if missing),
    /// each only if no file of that name is there. Returns the files written.
    pub fn initialize(directory: &Path) -> anyhow::Result<Vec<PathBuf>> {
        fs::create_dir_all(directory).with_context(|| format!("making {}", directory.display()))?;
        let mut written = Vec::new();
        for (name, text) in STARTERS {
            let path = directory.join(name);
            // create_new checks and creates in one step: an owner's file is never replaced.
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    file.write_all(text.as_bytes())
                        .with_context(|| format!("writing {}", path.display()))?;
                    written.push(path);
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(error).with_context(|| format!("writing {}", path.display()));
                }
            }
        }
        Ok(written)
    }

    /// Reads server.cfg at `path` and every file it runs. Opens and creates nothing, but
    /// `set verbosity` changes the log's level at once.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let path = path.canonicalize().context("server.cfg")?;
        let root = path.parent().context("server.cfg directory")?.to_path_buf();
        let mut settings = Settings::default();
        settings.file(&root, &path, &mut Vec::new())?;
        let db = root.join("db");
        settings.resources = root.join("resources");
        settings.accounts = db.join("profiles.redb");
        settings.script_database = db.join("framework.sqlite");
        settings.world_database = db.join("world.sqlite");
        settings.config_directory = root;
        Ok(settings)
    }

    /// One line, cut into words: `args[0]` is the directive.
    fn directive(
        &mut self,
        root: &Path,
        args: &[String],
        stack: &mut Vec<PathBuf>,
    ) -> anyhow::Result<()> {
        let Some((name, rest)) = args.split_first() else {
            return Ok(());
        };
        match name.as_str() {
            "exec" => {
                let [file] = rest else {
                    bail!("exec requires one relative file");
                };
                self.file(root, &root.join(file), stack)?;
            }
            "ensure" | "start" => {
                let [resource] = rest else {
                    bail!("{name} takes one resource name (its folder's name) or a [category]");
                };
                self.start(resource)?;
            }
            "add_ace" | "remove_ace" | "add_principal" | "remove_principal" => {
                self.permission(&args.join(" "))?
            }
            "endpoint_add_udp" => self.udp = Some(endpoint(name, rest, self.udp)?),
            "endpoint_add_tcp" => self.tcp = Some(endpoint(name, rest, self.tcp)?),
            "sv_hostname" => {
                let [hostname] = rest else {
                    bail!("sv_hostname requires one quoted name");
                };
                if hostname.is_empty()
                    || hostname.chars().count() > MAX_HOSTNAME
                    || hostname.chars().any(char::is_control)
                {
                    bail!("invalid server name");
                }
                self.hostname = Some(hostname.clone());
            }
            "sv_maxclients" => {
                let [count] = rest else {
                    bail!("sv_maxclients requires a number");
                };
                let count = count.parse::<usize>().context("invalid capacity")?;
                let ceiling = romevi_session::PLAYER_CEILING;
                if !(2..=ceiling).contains(&count) {
                    bail!("sv_maxclients must be 2 to {ceiling}");
                }
                self.capacity = Some(count);
            }
            "set" => {
                let [key, value] = rest else {
                    bail!("set requires a key and one quoted value");
                };
                self.setting(key, value)?;
            }
            "sets" => moved_to_portal("sets"),
            "add_blocked_name" => {
                let [word] = rest else {
                    bail!("add_blocked_name takes one word");
                };
                self.block_name(word)?;
            }
            _ => bail!("unsupported directive; see server.cfg.example"),
        }
        Ok(())
    }

    /// Reads one file and runs its lines. `stack` holds the files being read (server.cfg
    /// first), so a file cannot run itself or one that runs it.
    fn file(&mut self, root: &Path, path: &Path, stack: &mut Vec<PathBuf>) -> anyhow::Result<()> {
        let path = path.canonicalize().context("included config file")?;
        if !path.starts_with(root) || stack.contains(&path) || stack.len() >= MAX_DEPTH {
            bail!("config include escapes its directory, cycles or exceeds depth 8");
        }
        if fs::metadata(&path)?.len() > MAX_FILE {
            bail!("config file exceeds 64 KiB");
        }
        let text = fs::read_to_string(&path)?;
        // It may have grown since it was measured.
        if text.len() as u64 > MAX_FILE {
            bail!("config file exceeds 64 KiB");
        }
        // Errors name the file as the owner knows it: its place in server.cfg's folder.
        let shown = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        stack.push(path);
        let result = self.lines(root, &shown, &text, stack);
        stack.pop();
        result
    }

    fn lines(
        &mut self,
        root: &Path,
        shown: &str,
        text: &str,
        stack: &mut Vec<PathBuf>,
    ) -> anyhow::Result<()> {
        for (index, line) in text.lines().enumerate() {
            let number = index + 1;
            let args = words(line).with_context(|| format!("{shown}:{number}"))?;
            let Some(first) = args.first() else {
                continue;
            };
            let first = first.clone();
            self.directive(root, &args, stack)
                .with_context(|| format!("{shown}:{number} directive {first}"))?;
        }
        Ok(())
    }

    /// `ensure`/`start`: the first mention of a name keeps its place; later ones do nothing.
    fn start(&mut self, name: &str) -> anyhow::Result<()> {
        if !crate::resources::is_category(name) {
            resource::check_name(name)?;
        }
        if self.starts.iter().any(|started| started == name) {
            return Ok(());
        }
        if self.starts.len() >= resource::MAX_RESOURCES {
            bail!("resource limit exceeded");
        }
        self.starts.push(name.to_owned());
        Ok(())
    }

    /// A permission line. A change that changes nothing (a grant made twice, removing what is
    /// not there) is a note, not a reason to stop.
    fn permission(&mut self, line: &str) -> anyhow::Result<()> {
        let change = match romevi_script::ace::Change::parse(line) {
            None => bail!("not a permission command"),
            Some(Err(why)) => bail!(why),
            Some(Ok(change)) => change,
        };
        if let Err(why) = self.permissions.apply(&change) {
            warn!("setting", "server.cfg: {line}: {why}");
        }
        Ok(())
    }

    /// `add_blocked_name`: one word, trimmed.
    fn block_name(&mut self, word: &str) -> anyhow::Result<()> {
        let word = word.trim();
        let max = crate::names::MAX_LEN;
        if word.is_empty()
            || word.chars().count() > max
            || word.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            bail!("add_blocked_name takes one word of up to {max} characters");
        }
        if self.blocked_names.len() >= MAX_BLOCKED_NAMES {
            bail!("at most {MAX_BLOCKED_NAMES} blocked names");
        }
        self.blocked_names.push(word.to_owned());
        Ok(())
    }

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

/// An `endpoint_add_udp`/`endpoint_add_tcp` line: one address, given once.
fn endpoint(
    name: &str,
    rest: &[String],
    earlier: Option<SocketAddr>,
) -> anyhow::Result<SocketAddr> {
    let [address] = rest else {
        bail!("{name} takes one \"ip:port\"");
    };
    if earlier.is_some() {
        bail!("one {name} line at most (the server listens on one address)");
    }
    address.parse().context("invalid endpoint address")
}

#[cfg(test)]
mod tests {
    use super::*;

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
        settings.directive(Path::new("."), &args, &mut Vec::new())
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
        let mut settings = Settings::default();
        for n in 0..resource::MAX_RESOURCES {
            run(&mut settings, &format!("ensure r{n}")).unwrap();
        }
        // A name already there is still fine; a new one is not.
        run(&mut settings, "ensure r0").unwrap();
        let error = format!("{:#}", run(&mut settings, "ensure one-more").unwrap_err());
        assert!(error.contains("resource limit exceeded"), "{error}");
        assert_eq!(settings.starts.len(), resource::MAX_RESOURCES);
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
        assert!(
            fails(&format!("sv_hostname \"{}\"", "n".repeat(65))).contains("invalid server name")
        );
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
            .directive(Path::new("."), &[], &mut Vec::new())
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
        let settings = Settings::load(&folder.0.join("server.cfg")).unwrap();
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
        let settings = Settings::load(&server_cfg).unwrap();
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
            let error = format!("{:#}", Settings::load(&server_cfg).unwrap_err());
            // The file and the line at fault are named.
            assert!(error.contains("permissions.cfg:3"), "{error}");
            assert!(error.contains("server.cfg:2"), "{error}");
        }

        let refused = "config include escapes its directory, cycles or exceeds depth 8";
        folder.write("permissions.cfg", "exec server.cfg\n");
        let error = format!("{:#}", Settings::load(&server_cfg).unwrap_err());
        assert!(error.contains(refused), "{error}");

        // A file outside server.cfg's folder.
        let inside = folder.0.join("server");
        fs::create_dir_all(&inside).unwrap();
        folder.write("outside.cfg", "ensure outside\n");
        let nested_cfg = inside.join("server.cfg");
        fs::write(&nested_cfg, "exec ../outside.cfg\n").unwrap();
        let error = format!("{:#}", Settings::load(&nested_cfg).unwrap_err());
        assert!(error.contains(refused), "{error}");
        fs::write(&nested_cfg, "exec missing.cfg\n").unwrap();
        let error = format!("{:#}", Settings::load(&nested_cfg).unwrap_err());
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
            Settings::load(&nested_cfg)
        };
        assert_eq!(chain(8).unwrap().starts, strings(&["deepest"]));
        let error = format!("{:#}", chain(9).unwrap_err());
        assert!(error.contains(refused), "{error}");

        // The same file twice in a row is fine.
        fs::write(inside.join("twice.cfg"), "ensure twice\n").unwrap();
        fs::write(&nested_cfg, "exec twice.cfg\nexec twice.cfg\n").unwrap();
        assert_eq!(
            Settings::load(&nested_cfg).unwrap().starts,
            strings(&["twice"])
        );

        // Size: 64 KiB at most.
        let mut big = "# padding\n".repeat(6554);
        big.truncate(65537);
        assert_eq!(big.len(), 65537);
        fs::write(&nested_cfg, &big).unwrap();
        let error = format!("{:#}", Settings::load(&nested_cfg).unwrap_err());
        assert!(error.contains("config file exceeds 64 KiB"), "{error}");
        big.truncate(65536);
        fs::write(&nested_cfg, &big).unwrap();
        Settings::load(&nested_cfg).unwrap();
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
}
