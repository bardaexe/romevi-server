# B-d Configuration and command line: behaviour specification

Phase B of the licensing plan (`licensing/PLAN.md`, section 7). This is everything the writer
gets besides the tree with the items removed. Stubs in the tree are tagged `B-d §<section>
<item>`.

## Package

**Files:** `crates/romevi-server/src/config.rs`, `crates/romevi-server/src/config/tokenize.rs`,
`crates/romevi-server/src/config/values.rs`, `crates/romevi-server/src/bin/romevi-server.rs`,
`server.cfg.example`.

**Items removed** (one line each):

| § | Item | File |
|---|---|---|
| 1.1 | `struct Settings` (only four fields are left in the stub) | `config.rs` |
| 1.2 | `Settings::initialize` | `config.rs` |
| 1.3 | `Settings::load` | `config.rs` |
| 1.4 | `Settings::file` (reading one file, includes) | `config.rs` |
| 1.5 | `Settings::directive` | `config.rs` |
| 1.6 | the module's doc comment and its `use std::...`, `mod tokenize;`, `mod values;` lines | `config.rs` |
| 2.1 | `fn words` (the tokenizer) and the module's doc comment and `use` line | `config/tokenize.rs` |
| 3.1 | `Settings::setting` (in its own `impl Settings` block) and the module's doc comment and `use super::Settings;` | `config/values.rs` |
| 4.1 | `struct Cli`, `enum Command` (the command line) | `bin/romevi-server.rs` |
| 4.2 | `struct ServeOptions` | `bin/romevi-server.rs` |
| 4.3 | `fn main` | `bin/romevi-server.rs` |
| 4.4 | `fn serve` | `bin/romevi-server.rs` |
| 4.5 | `fn inspect` | `bin/romevi-server.rs` |
| 4.6 | `fn open_accounts` | `bin/romevi-server.rs` |
| 5.1 | three lines of the starter file | `server.cfg.example` |
| 6 | four tests in `config.rs` `mod tests` | `config.rs` |

**Names and signatures that must stay** (other code calls them by these):

| Name | Signature | Called by |
|---|---|---|
| `romevi_server::config::Settings` | `pub struct`, `Debug` + `Default`, the public fields of §1.1 | the binary; `surface.rs`; tests |
| `Settings::initialize` | `pub fn initialize(directory: &Path) -> anyhow::Result<Vec<PathBuf>>` | the binary's `init`; tests |
| `Settings::load` | `pub fn load(path: &Path) -> anyhow::Result<Self>` | the binary; `surface::check_config_line` (used by `crates/romevi-api`); tests |
| `Settings::directive` | `fn directive(&mut self, root: &Path, args: &[String], stack: &mut Vec<PathBuf>) -> anyhow::Result<()>` (private; method of `Settings` in `config.rs`) | the owner's test `the_listen_address_is_udp_and_an_old_tcp_line_still_starts_the_server` |
| `Settings::setting` | `fn setting(&mut self, key: &str, value: &str) -> anyhow::Result<()>`, visible to `config.rs` (`pub(super)`), **in `config/values.rs`** | `directive` |
| `config::words` | `pub(crate) fn words(line: &str) -> anyhow::Result<Vec<String>>` in `config/tokenize.rs`, re-exported from `config.rs` as `pub(crate) use tokenize::words;` (that line stays) | `console.rs` (`exec` on the console) |

**What the writer must know about the surrounding code**

- `config.rs` keeps (owner's): the re-exports `pub(crate) use tokenize::words;`,
  `pub(crate) use values::{Takes, WORLD_SETTINGS, check_world_setting, switch};` and (tests)
  `values::world_setting`; `Settings::listen()` (reads `udp` and `tcp`, see §1.1); the private
  `fn moved_to_portal(what: &str)` which logs, on topic `setting`, the warning
  `server.cfg: <what> is ignored; set the server's page in the portal under Manage servers`.
- `config/values.rs` keeps (owner's): `enum Takes`, `WORLD_SETTINGS` (the shared world's
  settings and what each takes), `fn world_setting(name)`, `fn check_world_setting(name,
  value)` (returns the error `"<name> must be ..."`) and `fn switch(value)`.
- **`crates/romevi-api` reads these two source files as text** (`crates/romevi-api/src/facts.rs`,
  `match_arms`, and its own test `match_arms_are_read_as_rustfmt_writes_them`). It takes the
  directive names from the function whose text starts `fn directive(` in `config.rs` and the
  setting names from `fn setting(` in `config/values.rs`, and compares them with
  `crates/romevi-server/src/config.api.toml` both ways. So:
  - both must be methods (four-space indentation, rustfmt layout): the reader takes the body
    up to the first line that is exactly `    }`;
  - each name must appear as a string-literal pattern of a `match` arm at the start of a line
    (`"exec" => ...`, `"ensure" | "start" => ...`, or one pattern per line ending or starting
    with `|`); a guard (`"license_key" if ...`) is allowed;
  - no other line in those bodies may start with a string literal of only lowercase letters,
    digits and `_` that ends the line or is followed by `=>` or `|` (it would be read as a
    name); a message string on its own line ending in `,` is fine;
  - the first occurrence of the text `fn directive(` in `config.rs` (and of `fn setting(` in
    `values.rs`) must be the method itself (no doc comment or string mentioning it earlier);
  - the test module must start with the two lines `#[cfg(test)]` and `mod tests {`.
  The names that must be there are exactly the ones in §1.5 and §3.1 (they equal the
  `[[directive]]` and non-world `[[setting]]` entries of `config.api.toml`). The romevi-api
  build also runs every example of `config.api.toml` through `surface::check_config_line` (a
  one-line server.cfg loaded with `Settings::load` in a temporary folder): examples of
  `status = "refused"` entries must fail, all others must load.
- `crates/romevi-api/tests/reference.rs` `the_starter_server_cfg_has_every_setting` requires
  `server.cfg.example` to show, at the start of a line (a leading `#` is allowed), every active
  directive and every active `set <name>` (see §5.1).
- Logging is the crate's own macros: `info!(topic, ...)`, `warn!(topic, ...)`,
  `error!(topic, ...)`, `debug!(topic, ...)` (`crates/romevi-server/src/log.rs`); the topics
  used here are `setting`, `server`, `portal`, `resource`, `admin`, `player`.
- Docs that quote this code's messages (keep them true): `docs/HOSTING.md` (Start a host,
  Resources and configuration, Settings), `docs/site/owners/server-cfg.md`,
  `docs/site/owners/troubleshooting.md`, `docs/site/owners/install.md`,
  `docs/site/owners/console.md` ("Tools beside the server"), `config.api.toml`.

---

## 1. `config.rs`

### 1.1 `Settings`

The result of reading a server.cfg: plain data, `#[derive(Debug, Default)]`, every field
`pub`. Field names and types (the binary, `listen()` and the tests use them):

| Field | Type | Set by | Meaning |
|---|---|---|---|
| `hostname` | `Option<String>` | `sv_hostname` | the server's name for its owner |
| `tcp` | `Option<SocketAddr>` | `endpoint_add_tcp` | old name of the listen line; `listen()` uses it when `udp` is `None` |
| `udp` | `Option<SocketAddr>` | `endpoint_add_udp` | the UDP address the server listens on |
| `capacity` | `Option<usize>` | `sv_maxclients` | player slots asked for |
| `config_directory` | `PathBuf` | `load` | server.cfg's folder (canonical); the console's `exec` reads files there |
| `resources` | `PathBuf` | `load` | `<config_directory>/resources`; not configurable |
| `starts` | `Vec<String>` | `ensure`, `start` | resources and `[category]` names to start, in order, no duplicates |
| `accounts` | `PathBuf` | `load` | `<config_directory>/db/profiles.redb` (profiles, sign-in keys, bans, the server key) |
| `script_database` | `PathBuf` | `load` | `<config_directory>/db/framework.sqlite` (what resources save) |
| `world_database` | `PathBuf` | `load` | `<config_directory>/db/world.sqlite` (the shared world, money) |
| `world_weather` | `Option<u32>` | `set world_weather` | weather hash at start |
| `voice_radius` | `Option<f32>` | `set voice_radius` | voice range in metres; `None` = voice off |
| `blocked_names` | `Vec<String>` | `add_blocked_name` | extra words player names may not contain, in file order |
| `license_key` | `Option<String>` | `set license_key` | the portal key; never logged |
| `permissions` | `romevi_script::ace::Permissions` | `add_ace`, `remove_ace`, `add_principal`, `remove_principal` | applied in file order |
| `convars` | `Vec<(String, String)>` | other `set` lines | variables for resources and the shared world's settings, name and value |

The writer may add doc comments of their own.

### 1.2 `Settings::initialize(directory: &Path) -> anyhow::Result<Vec<PathBuf>>`

First-run set-up (`romevi-server init`). It must never replace or truncate a file the owner
already has.

- Creates `directory` and any missing parents.
- Writes two files into it, in this order: `server.cfg` with the text of the repository's
  `server.cfg.example`, and `permissions.cfg` with the text of `permissions.cfg.example`. Both
  texts are compiled into the program (`include_str!` of the files at the repository root,
  three levels up from `config.rs`), so the program needs no files beside it.
- Each file is created only if no file of that name exists, and the check and the creation
  must be one step (create-new semantics), so a file appearing in between is not overwritten.
  An existing file is skipped silently.
- Returns the paths it wrote (`directory.join(name)`), in the order above: two on a fresh
  folder, none when both exist. Any other I/O error (folder not writable...) is returned.

### 1.3 `Settings::load(path: &Path) -> anyhow::Result<Settings>`

- Resolves `path` to its canonical form; failure is an error with the context `server.cfg`.
  Its parent is the configuration folder (`root`); no parent is an error with the context
  `server.cfg directory`.
- Starts from `Settings::default()` and reads the file with §1.4 (empty include stack).
- Then sets `config_directory = root`, `resources = root/resources`, and the three databases
  in `root/db/`: `profiles.redb`, `framework.sqlite`, `world.sqlite` (fields in §1.1). It
  creates no folders and opens no database.
- Reading a file can have one side effect outside the struct: `set verbosity` changes the
  log level at once (§3.1). `surface::check_config_line` saves and restores the level around
  its call.
- Errors carry context, so that `format!("{:#}", error)` shows the file, the line number and
  the message of the line at fault (tests check the message with `{:#}`).

### 1.4 `Settings::file` (reading one file; includes)

Private; the writer chooses its name and signature (it is called by `load` and by `exec` in
§1.5, which passes `root` and the include stack). Behaviour:

| Rule | Value / message |
|---|---|
| The path is resolved to its canonical form | error context `included config file` when it fails (a missing file) |
| It must lie inside `root` (server.cfg's folder, subfolders allowed) | else error `config include escapes its directory, cycles or exceeds depth 8` |
| It must not be a file that is being read already (one of the files that include it, or itself) | same error |
| At most 8 files open at once: server.cfg plus 7 nested `exec`s; the 9th level fails | same error |
| Size at most 65536 bytes | else error `config file exceeds 64 KiB` |
| The text is read as UTF-8 | a read error is returned as it is |

The error text `config include escapes its directory, cycles or exceeds depth 8` is quoted in
`docs/site/owners/troubleshooting.md`: keep it exactly.

The same file may be `exec`ed twice one after the other (it is only refused while it is still
being read). Lines are split on `\n` with an optional `\r` before it. Each line is cut into
words by §2.1; a tokenizer error gets the context `<file>:<line>` (the file's path as
displayed, the line number counted from 1); an empty word list (blank line, comment) is
skipped; otherwise the words go to §1.5, and an error from it gets the context `<file>:<line>
directive <first word>`. The first error stops reading (the server does not start).

### 1.5 `Settings::directive(&mut self, root, args, stack)`

One line of server.cfg, already split into words: `args[0]` is the directive, the rest its
arguments. An empty `args` does nothing. Directive names are matched exactly (case
sensitive). Each directive takes an exact number of arguments; a wrong count is an error with
the message given. The directive names are an interface (§ above): exactly these, no others.

| Directive | Arguments | Effect | Errors (exact text) |
|---|---|---|---|
| `exec` | 1: a file | reads that file now (§1.4); the path is taken relative to `root` (server.cfg's folder), **not** to the including file | wrong count: `exec requires one relative file`; plus §1.4's errors |
| `ensure`, `start` (same meaning) | 1: a resource's folder name, or a `[category]` | appends the name to `starts` unless it is already there (the first position is kept; a repeat is silently ignored) | wrong count: `<directive> takes one resource name (its folder's name) or a [category]` (`<directive>` is the word used, `ensure` or `start`); a name that is not a category (`crate::resources::is_category`) must pass `romevi_session::resource::check_name`, whose error is returned as it is (e.g. its message contains `has capital letters` for `PolyZone`); a new name when `starts` already holds `romevi_session::resource::MAX_RESOURCES` (64): `resource limit exceeded` |
| `add_ace`, `remove_ace`, `add_principal`, `remove_principal` | as the permission command takes them | the words joined by single spaces are parsed with `romevi_script::ace::Change::parse`, and the change is applied to `permissions` with `Permissions::apply` | `parse` gives nothing: error `not a permission command`; `parse` gives an error message: that message as the error. **An error from `apply`** (the same grant twice, removing what is not there) **is not fatal**: log a warning on topic `setting`, `server.cfg: <the joined line>: <apply's message>`, and go on |
| `endpoint_add_udp` | 1: `ip:port` | `udp = Some(address)` | wrong count: `endpoint_add_udp takes one "ip:port"`; a second `endpoint_add_udp` line: `one endpoint_add_udp line at most (the server listens on one address)` (quoted in the docs); not a socket address: error context `invalid endpoint address` |
| `endpoint_add_tcp` | 1: `ip:port` | `tcp = Some(address)` (the old name; `listen()` decides) | wrong count: `endpoint_add_tcp takes one "ip:port"`; a second line: `one endpoint_add_tcp line at most (the server listens on one address)`; bad address: context `invalid endpoint address` |
| `sv_hostname` | 1: the name | `hostname = Some(name)`; a later line replaces an earlier one | wrong count: `sv_hostname requires one quoted name`; empty, more than 64 characters (Unicode scalar values) or any control character: `invalid server name` |
| `sv_maxclients` | 1: a number | `capacity = Some(n)` | wrong count: `sv_maxclients requires a number`; not an unsigned integer: error context `invalid capacity`; outside 2 to `romevi_session::PLAYER_CEILING` (128): `sv_maxclients must be 2 to 128` (the number from the constant; a kept test checks this text) |
| `set` | 2: name and value | §3.1 | wrong count: `set requires a key and one quoted value` |
| `sets` | any number | nothing; calls `moved_to_portal("sets")` (a warning; the server's page is set on the portal) | none |
| `add_blocked_name` | 1: a word | the word, with surrounding white space trimmed, is appended to `blocked_names` (duplicates are kept) | wrong count: `add_blocked_name takes one word`; empty after trimming, more than `crate::names::MAX_LEN` (20) characters, or containing a control or white-space character: `add_blocked_name takes one word of up to 20 characters` (number from the constant); when 4096 words are already there: `at most 4096 blocked names` |
| anything else | | | `unsupported directive; see server.cfg.example` (quoted in the docs and in the VS Code extension) |

Notes:

- Category names: `is_category` accepts `[name]` (brackets around a folder name without `[`,
  `]`, `/`, `\`, quotes or control characters, up to 66 bytes). `[a/b]` is therefore not a
  category, and as a resource name it fails `check_name`: an error.
- `ensure` does not check that the folder exists: a missing resource is reported when the
  resources load, not here (the romevi-api check loads `ensure chat` in an empty folder).
- `remove_ace group.admin command.quit allow` or `remove_principal ...` alone in a file must
  load (the warning only): romevi-api runs those examples.

### 1.6 Module lines

`config.rs` needs a module doc comment of the writer's own (what the module is: the reader of
the server.cfg directives the server supports; it never runs a shell or Lua), the `std` imports
the module uses, and `mod tokenize;` and `mod values;` (the re-exports that follow them stay).

## 2. `config/tokenize.rs`

### 2.1 `words(line: &str) -> anyhow::Result<Vec<String>>`

Splits one line of server.cfg (or of a file `exec`ed on the console) into words. It never
executes or expands anything. This is a file format: existing server.cfg files depend on it.

| Input | Result |
|---|---|
| White space (any Unicode white space) outside quotes | separates words; runs of it count once; leading and trailing white space give nothing |
| `#` outside quotes, anywhere (also in the middle of a word) | the rest of the line is a comment; the word before it, if any, ends there |
| `//` outside quotes | the same: the rest is a comment. A single `/` is an ordinary character (`a/b` is one word) |
| `"` or `'` outside quotes | opens a quoted part, closed by the **same** quote character; inside it everything is literal, including white space, `#`, `//`, `;` and the other quote character |
| Inside a quoted part: `\` followed by the quote character that opened it, or by `\` | that next character, once (`\"` gives `"`, `\\` gives `\`) |
| Inside a quoted part: `\` followed by anything else | a literal `\`, and the next character is read normally (so `"D:\Server\world.json"` keeps its single backslashes) |
| A quoted part next to other characters (`abc"d e"f`) | all one word (`abcd ef`) |
| An empty quoted part (`""` or `''`) | an empty word (so `set license_key ""` gives three words, the last empty) |
| `;` outside quotes | error `use one directive per line` |
| A quote still open at the end of the line | error `unterminated quoted value` |
| An empty line, or one that is only a comment | an empty list (not an error) |

Examples (all must hold):

- `sv_hostname "Leonida #1 // RP" # comment` gives `sv_hostname`, `Leonida #1 // RP`.
- `set world_population "D:\Server\world.json"` gives as third word `D:\Server\world.json`.
- `ensure core; ensure other` is an error.
- `set motd "hello world" // a comment` gives `set`, `motd`, `hello world` (the console test
  in `console.rs` relies on it).

The module needs a doc comment of the writer's own and whatever `use` lines the writer's code
needs.

## 3. `config/values.rs`

### 3.1 `Settings::setting(&mut self, key: &str, value: &str) -> anyhow::Result<()>`

A `set <key> <value>` line. Must live in `config/values.rs`, in an `impl Settings` block, as
a method whose text starts `fn setting(` with a `match` on `key` whose arms name each setting
below as a string literal (see the romevi-api constraint at the top). The module needs a doc
comment of the writer's own (the `set` values the server understands, and how each is
checked; values are never logged).

`key` is matched exactly. In order of precedence:

| Key(s) | Behaviour | Errors (exact text) |
|---|---|---|
| `world_population` | ignored; warning on topic `setting`: `server.cfg: world_population is no longer used (the shared world's population was removed); remove the line` | none |
| `world_weather` | `world_weather = Some(hash)`; the value is an unsigned 32-bit integer | not one: error context `invalid weather hash` |
| `voice_radius` | `voice_radius = Some(metres)`; a 32-bit float, finite, from 1 to 100 inclusive | not a number: error context `invalid voice radius`; out of range or not finite: `voice radius must be 1 to 100 metres` (quoted in troubleshooting.md) |
| `license_key` with an empty value | `license_key = None` (no key yet; the binary refuses to start then) | none |
| `license_key` | `license_key = Some(value)`; the value must start with `romevi_sk_` and be at most 96 bytes | else `license_key must be the key from the portal (romevi_sk_...)` (quoted in troubleshooting.md). The value is never logged |
| `sv_description`, `sv_tags`, `sv_region`, `sv_icon`, `sv_banner` | ignored; `moved_to_portal(key)` (a warning) | none |
| `verbosity` | parses the value with `crate::log::Level::parse` and sets the log level at once with `crate::log::set_level` | unknown level: error context `verbosity is error, warn, info, debug or trace` |
| `master_directory`, `launcher_files`, `game_files`, `directory_endpoint` | ignored, whatever the value; warning on topic `setting`: `server.cfg: <key> was removed (the portal runs the server list and the downloads now); remove the line` (quoted in HOSTING.md and server-cfg.md). Not stored as a variable | none |
| `portal_url`, `public_game_port`, `resources_path`, `require_launcher`, `accounts_database`, `script_database`, `world_database`, `game_mode`, `story_host_profiles` | refused | `<key> is no longer a server.cfg setting; see server.cfg.example` (quoted in the docs and the VS Code extension) |
| a shared-world setting (`world_setting(key)` is `Some`, i.e. a name in `WORLD_SETTINGS`) | the value is checked with `check_world_setting(key, value)`; then stored in `convars` as `(key, value with surrounding white space trimmed)`, replacing an earlier value for the same key | the error of `check_world_setting` as it is (`<key> must be ...`); no count limit applies to these |
| anything else: a variable for resources (`Server.GetSetting`) | stored in `convars` as `(key, value)` (value as given), replacing an earlier value for the same key | name not 1 to 64 bytes, or containing anything but ASCII letters, digits, `_`, `-`, `.`, `:`: `a variable's name is up to 64 letters, digits, _ - . or :`; value longer than 1024 bytes or containing a control character: `a variable's value is up to 1024 characters on one line`; a new name when `convars` already holds 256 entries (shared-world settings included): `at most 256 variables` |

Values are never logged (no message above contains one). Where a replaced entry goes in the
list (kept in place or moved to the end) the writer chooses: only the last value of a name
counts, and each name appears once.

## 4. `bin/romevi-server.rs`

The program `romevi-server`. It takes no settings of its own: every setting is a server.cfg
line (owner's decision). Documented in `docs/HOSTING.md` ("Settings", last paragraphs) and
`docs/site/owners/console.md` ("Tools beside the server"). Use `clap` (derive), as now.

### 4.1 The command line (`Cli`, `Command`)

Program name `romevi-server`, about text `Dedicated server for ROME VI multiplayer sessions`,
`--version` from the package version, `--help`. One optional subcommand (kebab-case names):

| Subcommand | Options (long only) | What it does |
|---|---|---|
| (none) | | the same as `serve` with no options |
| `init` | `--directory <folder>` (default `.`) | §1.2 in that folder; prints `Created <path>` for each file written, then `Review server.cfg, then run romevi-server from this folder.`; exit 0 |
| `serve` | `--config <file>` (optional) | §4.4 |
| `server-key` | `--accounts <file>` (default `db/profiles.redb`) | opens the profile store (§4.6, no extra words, no portal) and prints the server key: the fingerprint (64 hex) of the identity made from the store's transport secret (the kept `fn server_identity`, whose errors say `reading the server key` and `making the server's certificate`) |
| `auth-key` | `--accounts <file>` (default `db/profiles.redb`) | opens the store the same way and prints the sign-in public key (`Auth::public_key()`) |
| `profiles` | `--accounts <file>` (default `db/profiles.redb`) | opens the store the same way and prints one line per profile (`store().profiles()`): `<id>  <name left-aligned in 20 columns>  account: <account>  last seen <last_seen>` (two spaces between the parts) |
| `inspect` | `--server <ip:port>` (default `romevi_session::DEFAULT_ADDRESS`, `127.0.0.1:46060`); `--server-key <key>` (optional, a `romevi_quic::Fingerprint`); `--name <text>` (default `romevi-inspect`; accepted for older scripts and ignored) | §4.5 |

The subcommands' help texts (the writer's words) say: `init` writes server.cfg and
permissions.cfg without overwriting; `serve` runs server.cfg from the current folder or next
to the program (also what no subcommand does) and needs the portal license key; `server-key`
prints the key players' games check, kept in `db/profiles.redb` (keep `db` when moving);
`auth-key` prints the sign-in public key for the launcher's settings; `profiles` lists player
profiles; `inspect` lists connected players without taking a seat, and `--server-key` is needed
for a server on another PC.

Options that earlier builds had (`--listen`, `--udp-listen`, `--capacity`, `--name` on serve,
`--voice-radius`, `--world-weather`, `--directory` on serve, `--blocked-names`,
`--master-directory`, `--launcher-files`, `--game-files`) and the `directory` subcommand do not
exist: clap refuses them. There is no `+exec` form; only `--config`.

The store-reading subcommands must not keep the database open longer than they need (only one
process can open it; the docs say to run them while the server is stopped).

### 4.2 `ServeOptions`

`clap::Args`, `Default`: one optional `--config <file>`: the .cfg file to run instead of the
server.cfg found by `find_config`; that file's folder holds `resources` and `db`.

### 4.3 `fn main() -> anyhow::Result<()>`

Parses the command line and runs the subcommand (table in §4.1). An error ends the program
with a non-zero code and anyhow's message (the default `main` returning `Result`).

### 4.4 `fn serve(options: ServeOptions) -> anyhow::Result<()>`

Starts the dedicated server. Nearly all of this function was the owner's; its steps, messages
and order are the owner's design and must stay as described. The messages in quotes are
exact; those marked (docs) are quoted in the owner's docs.

1. **Find server.cfg.** `options.config` if given, else the kept `find_config()` (server.cfg in
   the current folder, else beside the program). None: error `No server.cfg in this folder or
   next to the program. Run `romevi-server init` to make one, then add your license key.` (the
   inner backticks are literal). Found: log `info!("server", "reading <path>")`, then
   `Settings::load(path)?`.
2. **License key.** The portal is `romevi_server::auth::portal::DEFAULT_PORTAL` (sign-in and
   license use the same portal). Take `license_key` out of the settings; none: error (docs)
   `server.cfg has no license_key: create a server on the ROME VI portal (Servers > New
   server) and set its key with `set license_key "romevi_sk_..."`` (one line; the backticks
   and quotes are literal). Make `portal::Portal::new(portal_url, &key)` in an `Arc`.
3. **Listen address.** `settings.listen()`; if it returns a warning, log it with
   `warn!("setting", ...)`.
4. **Databases.** Create the folder of `accounts` (`db/`) if missing; failure: context
   `making <folder>`.
5. **Profiles and the server key.** `open_accounts(&accounts, &settings.blocked_names,
   Some(portal_url))` (§4.6); `server_identity(profiles.store())`; log `info!("server",
   "server key <fingerprint>")` (docs: install.md shows `server key 3f9a…`). If
   `romevi_quic::keylog::path()` is set, log `warn!("server", ...)` with
   `romevi_quic::keylog::warning(&path)`.
6. **Capacity.** `capacity = settings.capacity` or `romevi_session::MAX_PLAYERS` (8).
7. **License lease first** (a key runs one server at a time). Build a `portal::Report` with
   `hostname` = `sv_hostname` or `ROME VI dedicated server`, `game_mode` =
   `romevi_session::MODE`, `version` = `romevi_session::VERSION`, `port` = the listen port,
   `max_players` = capacity, `key` = the server key's fingerprint as text. `portal::open_lease
   (&license, &report)`, context `opening the license lease`.
8. **The plan's slot cap.** If `lease.max_players < capacity`: if `lease.max_players < 2`, error
   `the license's plan allows <n> players; a server needs 2`; otherwise warn on topic `portal`
   `the license's plan allows <n> player slots; server.cfg asked for <capacity>` and lower
   `capacity` to `lease.max_players`. The report used from here on carries the final capacity.
9. **Assets.** `portal::load_assets(&license)`, context `loading portal assets`.
10. **Bind.** `Server::bind_accounts_as(ServerOptions { listen, capacity, key: String::new() },
    &identity)`, context `starting the dedicated server on UDP <listen>`.
11. **Configure, in this order:** `set_name(<hostname or "ROME VI dedicated server">)`;
    `set_world(&world_database, world_weather)`; `set_slot_limit(lease.max_players)`;
    `set_permissions(<the settings' permissions>)` (before any resource can ask);
    `set_owner(lease.owner.clone())`; `set_portal_id(lease.server_id.clone())`;
    `set_convars(<the settings' convars>)`; `set_config_directory(<config_directory>)`; if
    `starts` is empty, warn on topic `resource` `server.cfg starts no resources; add `ensure
    <name>` lines to run some`; `set_resources_with_assets(resources, script_database, starts,
    assets)`; if `voice_radius` is set, `set_voice(radius)`.
12. **Log** `info!("server", "<hostname or default> on UDP <server.local_addr()> · <capacity>
    slots")` (the separator is ` · `, a middle dot with spaces), and
    `debug!("player", "profiles in <accounts path> · sign-in key <profiles.public_key()> ·
    accounts from <profiles.portal()>")`.
13. `set_accounts(profiles)`. If `lease.owner` is `None`, warn on topic `admin` `the portal did
    not name this server's owner; only permissions.cfg's admins can run admin commands`.
14. `keep_lease(license.clone(), report, lease)`.
15. **Shutdown.** Make the kept `Shutdown { resources: server.handle(), connections:
    server.closer(), license, started: false }` in an `Arc`. Install a Ctrl+C / window-close
    handler (`ctrlc::set_handler`, crate feature `termination`) that calls `close("the window
    closed, or Ctrl+C", 0)`; failure: context `installing the shutdown handler`. Start the
    console with `server.console(<db folder>/console_history.txt, <a callback that calls
    close(<the reason it is given>, 0)>)`. Errors of the `set_...` calls, `bind`, `console`
    and `keep_lease` end start-up (`?`).
16. Log `info!("portal", "licensed · listed on the portal while running")` and
    `info!("server", "ready · type help for commands, quit to stop")`.
17. `server.run()` (context `running the dedicated server`). On an error: log it with
    `error!("server", "{error:#}")` and `close("it failed", 1)`. When it returns:
    `close("the server stopped", 0)`. (`close` never returns; it exits the process.)

### 4.5 `fn inspect(server: SocketAddr, key: Option<Fingerprint>, name: &str) -> Result<()>`

(Name and parameters the writer chooses; `--name` is ignored.) Lists who is on a running
server without taking a seat.

- Trust: with `--server-key`, `romevi_quic::Trust::Key(key)`; without, `Trust::Loopback` (a
  server on this PC is taken as it is).
- `romevi_session::inspect(server, trust, "")`. Error context: without a key and with a
  non-loopback address, `requesting the player list (a server on another PC needs
  --server-key)`; otherwise `requesting the player list`.
- Prints `<players>/<capacity> connected`, then one line per player: `<id>  <name>` and, when
  the player's motion has a transform, `  (<x>, <y>, <z>)` after it, each coordinate with two
  decimals (the position from the transform).

### 4.6 `fn open_accounts(path, blocked: &[String], portal: Option<&str>) -> Result<Auth>`

The profile store with sign-in. Name rules: `romevi_server::names::Rules::default()` with the
`add_blocked_name` words added (`with_words`, which takes one word per line). Open
`romevi_server::accounts::Store::open(path, rules)`. Portal keys: with a portal URL,
`PortalKeys::online(url, &store)` (fetches the portal's keys); without (the tools that only read
the store), `PortalKeys::fixed(DEFAULT_PORTAL, <empty>)`. Return `Auth::new(store, keys)`.

## 5. `server.cfg.example`

### 5.1 The three lines

The starter file is the owner's; three of its lines are to be written again, each under the
comment already above it:

| Where | Line to write | Facts |
|---|---|---|
| "Network" section, after the comment about where players connect | the `endpoint_add_udp` line | listens on `127.0.0.1:46060` (this PC only; the comment says to use `0.0.0.0:46060` for others) |
| "Players" section, after the comment on slots | the `sv_maxclients` line | 8 slots |
| after the comment on how far voices carry | the `set voice_radius` line | 30 metres |

Each must be an active line (not commented out) starting with the directive (`endpoint_add_udp`,
`sv_maxclients`, `set voice_radius`): the reference test reads them that way, and the starter
test (§6.2) expects capacity 8 and voice radius 30 after `init`.

## 6. Tests

### 6.1 Owner tests that stay and must pass unchanged

- `config.rs`: `the_listen_address_is_udp_and_an_old_tcp_line_still_starts_the_server`
  (directive `endpoint_add_udp`/`endpoint_add_tcp`, `listen()`, one line of each at most);
  `every_shared_world_setting_is_a_server_cfg_line_and_bad_values_fail` (`load` of a file with
  `sv_maxclients 64` and every shared-world setting; bad values fail with `<key> must be`;
  `sv_maxclients 1` and `129` fail with `sv_maxclients must be 2 to 128`).
- `console.rs` tests that run `exec` (they use `words`).
- `features.rs`, `money/tests.rs`, `world.rs`, `surface.rs` tests (they use the kept
  `values.rs` items).
- `crates/romevi-api`: `facts.rs` `match_arms_are_read_as_rustfmt_writes_them`, and
  `tests/reference.rs` (including `the_starter_server_cfg_has_every_setting`); the whole
  `cargo test -p romevi-api` must pass (it reads §1.5 and §3.1 from the source and runs every
  example of `config.api.toml`).

### 6.2 Tests the writer adds (in `config.rs` `mod tests`, or the binary for §4)

1. **Tokenizer.** The four examples of §2.1; single quotes; an escaped quote and an escaped
   backslash inside quotes; a quote inside the other kind of quotes; `""` gives an empty word;
   a comment-only line and a blank line give no words; an unterminated quote is an error;
   `a/b` stays one word.
2. **Start order.** `ensure` of `base`, `core`, `base`, `[gameplay]`, `[my scripts]` leaves
   `starts` = `base`, `core`, `[gameplay]`, `[my scripts]`; `start` behaves the same;
   `ensure PolyZone` fails with an error whose `{:#}` text contains `has capital letters`;
   `ensure [a/b]` fails; the 65th distinct name fails with `resource limit exceeded`; a wrong
   argument count fails.
3. **Variables and settings.** `set mysql_connection_string secret` stores that pair;
   `set "two words" x` fails; setting a variable twice keeps one entry with the last value;
   the 257th variable fails, a re-set of an existing one at 256 does not; a value of 1025
   bytes fails; every refused key of §3.1 fails with `<key> is no longer a server.cfg
   setting`; `set license_key ""` leaves `license_key` `None`, `set license_key nope` fails,
   `romevi_sk_` followed by 87 characters (97 bytes) fails; the ignored keys
   (`master_directory on`, `master_directory maybe`, `launcher_files ...`, `game_files ...`,
   `directory_endpoint ...`, `world_population ...`) load and add no variable; the page lines
   (`set sv_description ...`, `set sv_region ...`, `set sv_icon ...`, `sets Discord ...`) load;
   `set voice_radius 0.5` and `set voice_radius nan` fail; `set world_weather abc` fails;
   a shared-world setting with spaces around its value is stored trimmed.
4. **Other directives.** `endpoint_add_udp 0.0.0.0:46060` sets `udp`; `sv_hostname` of 65
   characters fails, of 64 loads; `add_blocked_name badword` and `other` give
   `["badword", "other"]`; `add_blocked_name "two words"` fails; a 21-character word fails;
   an unknown directive fails with `unsupported directive; see server.cfg.example`.
5. **Starter file.** `initialize` into a fresh temporary folder, then `load` its server.cfg:
   `hostname` is `My ROME VI server`, `capacity` 8, `voice_radius` 30, `world_weather` none,
   `starts` empty, and the three database paths and `resources` are under that folder.
6. **Owner's files are kept; includes.** `initialize` on a fresh folder returns two paths;
   after the owner writes their own server.cfg (`sv_hostname "Owner's server"`, `exec
   permissions.cfg`, `ensure core`), `initialize` returns none and the file is unchanged;
   loading it gives that name and `starts` = `core`. A permissions.cfg with: an account put in
   `group.admin` twice (the second is a warning, not an error), ACEs letting `resource.ox_lib`
   run the four permission commands, `group.mod` allowed `command.kick`, `group.admin` inheriting
   `group.mod`, a deny of `command.quit` for `group.admin` and then its removal: after `load`,
   the account is a member of `group.admin`, is allowed `command.quit` and `command.kick`;
   `resource.ox_lib` is allowed `command.add_principal` but not `command.quit`. Each of
   `add_principal account:3f2a group.admin`, `add_ace group.mod command maybe`,
   `add_ace group.admin` alone in permissions.cfg makes `load` fail. permissions.cfg containing
   `exec server.cfg` makes `load` fail (cycle); `exec ../outside.cfg` fails (escape);
   server.cfg with a chain of 7 nested `exec`s (8 files open at once) loads, with 8 nested
   (9 files) fails; a 65537-byte file fails with `config file
   exceeds 64 KiB`; the same file `exec`ed twice in a row loads; an error message (`{:#}`)
   names the file and the line number.
7. **Command line** (in the binary, with `Cli::try_parse_from`): no arguments gives no
   subcommand; `serve --config x.cfg`; `init` defaults `--directory` to `.`; `inspect` defaults
   `--server` to `127.0.0.1:46060` and accepts `--name`; `serve --listen 0.0.0.0:1` and
   `serve --capacity 4` are refused.

Each test that writes files uses its own folder under the system temporary folder (a random
name) and removes it at the end.

## 7. After the rewrite

Run `cargo fmt` on `romevi-server`, `cargo test --workspace`. No doc text changes are needed
for B-d (the messages above are the documented ones); if one is changed anyway, update
`docs/site/owners/troubleshooting.md` / `server-cfg.md` and sync the docs to the portal as the
plan says.
