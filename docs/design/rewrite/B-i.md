# B-i Manifests, scripts, docs: behaviour specification

Phase B of the licensing plan (`licensing/PLAN.md`, section 7). This is everything the writer
gets besides the tree with the lines removed. Marks in the tree are `# B-i stub` (TOML) and
`<!-- B-i §<n>: to be rewritten -->` (Markdown).

## Package

**Files and what happens to them:**

| § | File | Removed | The writer |
|---|---|---|---|
| 1 | `Cargo.toml` (workspace) | lines marked `# B-i stub` | writes the whole file anew |
| 2 | `crates/romevi-server/Cargo.toml` | lines marked `# B-i stub`; the comment on the crate's future deleted | writes the whole file anew |
| 3 | `rust-toolchain.toml` | all five lines marked | writes the file anew |
| 4 | `Cargo.lock` | deleted and restored identical by the remover | nothing: never edit or regenerate it |
| 5 | `.gitignore` | lines 1-12 | writes the ignore rules again |
| 6 | `LICENSE` | 19 blank lines (perhaps already restored by the remover) | puts the blank lines back if they are missing |
| 7 | `scripts/Package-Server.ps1` | the whole file | writes the script anew |
| 8 | `scripts/Build-Linux.ps1` | the whole file | writes the script anew |
| 9 | `README.md` | six passages | says the same facts in their own words |
| 10 | `docs/HOSTING.md` | nine passages and some blank lines | the same |
| 11 | `docs/moderation.md` | the heading and lines 10-19 | the same |

**Interfaces that must stay:** package names, the workspace version `0.1.0`, every
dependency and feature set (so that the restored `Cargo.lock` stays valid unchanged with
`--locked`); the toolchain pin; the scripts' parameters, output paths and the package layout
CI and the portal publishing rely on (`.github/workflows/release.yml`); the shipped file names.

**Rules for the docs:** say the same facts, in your own sentences, in the place of the
placeholder; keep the surrounding owner text flowing (some passages begin or end mid-sentence,
noted below). Do not copy wording you may remember from elsewhere. After the rewrite, the docs
changed here (`README.md`, `docs/HOSTING.md`, `docs/moderation.md`) are synced to the portal
as the plan requires.

---

## 1. `Cargo.toml` (the workspace manifest)

Facts the file must state (values are fixed; layout and comments are the writer's):

| Table | Key | Value |
|---|---|---|
| `[workspace]` | `resolver` | `"3"` |
| | `members` | the owner's list on the unmarked line 3, unchanged: `crates/romevi-session`, `crates/romevi-api`, `crates/romevi-server`, `crates/romevi-script`, `crates/romevi-script-plugin`, `crates/romevi-script-loader`, `crates/romevi-voice`, `crates/romevi-abi`, `crates/romevi-game`, `crates/romevi-client`, `crates/romevi-nui`, `crates/romevi-quic`, `crates/romevi-prompts` |
| `[workspace.package]` | `version` | `"0.1.0"` (recorded for every member in `Cargo.lock`: must not change) |
| | `edition` | `"2024"` |
| | `rust-version` | `"1.89"` (the code uses let-chains, stable for edition 2024 since 1.88) |
| | `publish` | `false` |
| `[workspace.dependencies]` | the owner's lines 12-27 (path crates `romevi-session`, `romevi-quic` without default features, `romevi-abi`, `romevi-game`, `romevi-prompts`, `romevi-nui`, `romevi-script-loader`; `serde` with `derive`, `serde_json`, `hmac`, `sha2`, `getrandom`, `base64`, `hex`, `tracing-subscriber`) | unchanged |
| | `anyhow` | `"1.0.104"` (used by `romevi-api`, `romevi-server`) |
| | `clap` | `"4.6.9"` with feature `derive` (used by `romevi-server`) |
| | `thiserror` | `"2.0.21"` (used by `romevi-client`, `-game`, `-script-loader`, `-script`, `-server`, `-session`, `-voice`) |
| | `opus-pure` | `"0.2.4"` (used by `romevi-voice`; the lock has 0.2.6, which satisfies it) |
| | `tracing` | `"0.1.44"` (used by `romevi-client`, `-game`, `-voice`) |
| | `windows` | `"0.62.2"` (used by `romevi-client`, `-nui`, `-voice`) |
| `[workspace.lints.rust]` | `unsafe_op_in_unsafe_fn` | `"deny"` |
| | `unused_must_use` | `"deny"` |
| `[workspace.lints.clippy]` | `all` | level `"warn"`, priority `-1` |

Every version requirement must still be met by the version in `Cargo.lock`; do not raise one.
Check: `cargo metadata --locked` and `cargo check --workspace --locked`
succeed and `git diff Cargo.lock` is empty.

## 2. `crates/romevi-server/Cargo.toml`

| Part | Facts |
|---|---|
| `[package]` | `name = "romevi-server"`; a one-line `description` in the writer's words: the dedicated free-roam multiplayer server, which decides every rule; `version`, `edition`, `rust-version` and `publish` from the workspace; `license = "LicenseRef-ROMEVI-1.0"` (the owner's line 7); `autobins = false` |
| `[[bin]]` | one binary: `name = "romevi-server"`, `path = "src/bin/romevi-server.rs"` |
| a comment (writer's words) | this crate is to move to a private repository before the client is published; nothing in the client may depend on it; it uses `romevi-session` only for the wire format and for the client connection its tests drive |
| `[lints]` | `workspace = true` |

`[dependencies]` (all are used by the crate's code today; requirements and features exactly so):

| Dependency | Requirement | Used for |
|---|---|---|
| `anyhow` | workspace | errors everywhere |
| `thiserror` | workspace | error enums (`resources/catalog.rs`) |
| `ed25519-dalek` | `"2"` | checking the portal's signed join tickets |
| `zeroize` | `"1"` | wiping the license key (`portal.rs`) |
| `clap` | workspace | the command line |
| `romevi-session` | workspace | the wire format |
| `romevi-quic` | workspace, with feature `server` | QUIC, the server certificate |
| `romevi-script` | path `../romevi-script` | the Lua runtime (re-exports `mlua`) |
| `romevi-voice` | path `../romevi-voice` | the voice relay |
| `rusqlite` | `"0.38"`, features `bundled`, `hooks`, `limits` | the SQLite databases (authorizer hooks and limits in `resources/storage.rs`) |
| `getrandom` | `"0.3"` | random bytes |
| `hmac` | `"0.12"` | MACs (tickets) |
| `redb` | `"2"` | `db/profiles.redb` |
| `sha2` | `"0.10"` | hashes |
| `chacha20poly1305` | `"0.10"` | sealed messages to and from the launcher |
| `hkdf` | `"0.12"` | deriving the shared key with the launcher |
| `serde` | `"1"`, feature `derive` (the owner's line 38) | `Deserialize` in `resources/ui_api.rs` |
| `serde_json` | `"1"` | JSON |
| `x25519-dalek` | `"2"`, feature `static_secrets` | the sign-in key exchange (`StaticSecret`) |
| `base64`, `ureq`, `zip` (no default features, feature `deflate`), `ctrlc` (feature `termination`), `reedline` (`"0.53.0"`, feature `external_printer`, with the owner's comment on why 0.50 or later), `chrono` (`"0.4.46"`, no default features, feature `clock`), `crossterm` (`"0.29"`), `nu-ansi-term` (`"0.50"`) | the owner's lines 41-51, unchanged | |

No `[dev-dependencies]`. Same check as §1.

## 3. `rust-toolchain.toml`

One `[toolchain]` table: `channel = "1.98.1"`, `targets = ["x86_64-pc-windows-msvc"]`,
`components = ["rustfmt", "clippy"]`, `profile = "minimal"`. CI relies on it to pick the
toolchain (the Linux job adds the musl target itself).

## 4. `Cargo.lock`

Generated by Cargo, not written by anyone. The remover deletes it and restores it byte for
byte in the next commit. The writer must not edit it, delete it or let Cargo rewrite it: build
with `--locked`.

## 5. `.gitignore`

Lines 13-15 (the owner's rule for `/resources/*`) stay. Above them, rules that keep out of git:

- Cargo's build output: the `target/` folder.
- Log files: `*.log`.
- An owner's own configuration at the root: `server.cfg` and `permissions.cfg` (the tracked
  starters are the `.example` files).
- Two old local files: `server.env` and `population.json` (no code reads them any more; keep
  ignoring them so an old checkout stays clean).
- Databases: SQLite files (`*.sqlite`, and their `-shm` and `-wal` companions) and redb files
  (`*.redb`, and anything named `*.redb.*`).

Comments and order are the writer's.

## 6. `LICENSE`

The file is the owner's (written in phase A). The 19 removed lines were empty lines, matched by
git with empty lines of the GPL text that the file held at `86783b2`; no text of that time
remains. If the remover has not restored them, put one empty line back at each of these places
(numbers are the owner's sections):

1. after the title line;
2. after the copyright notice;
3. after the heading of section 1;
4. after section 1's paragraph;
5. after the heading of section 2;
6. after section 2's first paragraph (before its list of paths);
7. after that list;
8. after the no-warranty paragraph;
9. after the paragraph on where the GPL source is;
10. after the paragraph on the earlier outside contributor's code;
11. after the heading of section 3;
12. after section 3's list;
13. after the two-line heading of section 4;
14. after section 4's list;
15. after section 4's credit line;
16. after the heading of section 5;
17. after section 5's paragraph;
18. after the heading of section 6;
19. after section 6's paragraph (before the closing paragraph on SPDX lines).

## 7. `scripts/Package-Server.ps1`

Makes the server package (a folder and a zip of it) that CI uploads and publishes on the
portal. Runs under PowerShell 7 (`pwsh`) on **Windows and Linux** (CI runs it on
`windows-latest` and `ubuntu-latest`; see `.github/workflows/release.yml`, which calls
`./scripts/Package-Server.ps1 -Platform Windows -OutputDirectory "$env:RUNNER_TEMP/romevi-server-windows"`
and then moves `<OutputDirectory>.zip`). Starts with the license header lines the other
scripts have (`# Copyright (c) 2026 ROME VI and the ROME VI contributors.` and
`# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0`). Stops at the first error.

**Parameters**

| Parameter | Facts |
|---|---|
| `-Platform` | required; `Windows` or `Linux` (validated) |
| `-OutputDirectory` | optional; the package folder to create. Default: `target/packages/romevi-server-<windows|linux>-<yyyyMMdd-HHmmss>` under the repository |

**Steps and checks** (messages are the writer's unless quoted; these quoted ones are
user-facing and kept):

1. Refuse while the game runs: if a process named `romevi-game`, `romevi`, `larp`, `larp-mnk`
   or `larp-multiplayer` exists, stop with `Close the game before packaging a server build.`
2. The repository is the parent folder of the script's folder.
3. The program to ship: Windows `target/release/romevi-server.exe`; Linux
   `target/x86_64-unknown-linux-musl/release/romevi-server`. Missing: stop with
   `Build the <Platform> server first.`
4. The output folder (made absolute) must not exist: stop with `Choose a new output
   directory; existing host data will never be overwritten.` Create it.
5. Copy into it: the program; from the repository root `server.cfg.example`,
   `permissions.cfg.example`, `LICENSE`, `NOTICE.md`, `ADDITIONAL-TERMS.md`; the `LICENSES`
   folder with its contents.
6. Third-party licenses: require `cargo-about` (missing: stop with `Install cargo-about first:
   cargo install --locked cargo-about --features cli`); run `cargo about generate --locked`
   with manifest `crates/romevi-server/Cargo.toml`, config `about.toml`, template `about.hbs`,
   target `x86_64-pc-windows-msvc` (Windows) or `x86_64-unknown-linux-musl` (Linux), output
   `THIRD-PARTY-LICENSES.txt` in the package. A non-zero exit: stop with `cargo about could not
   list the libraries of the server.`
7. `docs/HOSTING.md` is shipped as `README.md` in the package (the rest of the documentation is
   on the docs site and is not shipped).
8. The assistant skills: for `port-fivem-resource` and `romevi-resources`, copy
   `tools/skills/<name>/SKILL.md` to `.claude/skills/<name>/SKILL.md` in the package; copy
   `tools/skills/mcp.json` to `.mcp.json` in the package.
9. `resources/` in the package is always created (empty when the repository has none: in CI
   `resources/` is not in git). If the repository has `resources/resources.txt`, copy it there.
   For each folder directly in the repository's `resources/` that holds a `manifest.lua`, copy
   all its files, keeping their paths relative to `resources/`. Only `.lua` and `.md` files and
   files named `LICENSE`, `COPYING` or `NOTICE` may ship; any other file stops the script with
   `Unexpected resource file type: <relative path>`. No databases, configurations or keys ever
   ship.
10. The example resources: if `examples/resources/` exists, copy every file in it (keeping the
    relative path, so they land in the `[examples]` category folder) into the package's
    `resources/`. Allowed extensions: `.lua`, `.md`, `.html`, `.css`, `.js`, `.json`, `.png`,
    `.jpg`, `.svg`, `.woff2`; any other stops with `Unexpected example resource file type:
    <relative path>`. A file that would replace one already copied in step 9 is skipped (the
    host's own resource wins).
11. The protocol: read `crates/romevi-session/src/lib.rs` and take the number in the line
    `pub const VERSION: &str = "<digits>";` as an integer; not found: stop with an error naming
    that constant and file.
12. `manifest.json` in the package (UTF-8 JSON), written after every other file:

    | Key | Value |
    |---|---|
    | `schema` | `1` |
    | `protocol` | the integer of step 11 |
    | `platform` | `windows` or `linux` |
    | `files` | one object per file in the package (all files, recursively, except `manifest.json` itself): `path` (relative, `/` separators), `size` (bytes), `sha256` (lower-case hex) |

13. Zip the folder's contents (the files at the top of the zip, not inside a folder) into
    `<output folder>.zip` beside the folder, and write that zip's path as the script's output.

Dot-files: on Linux PowerShell treats names starting with `.` as hidden. Make sure the file
listing for `manifest.json` and the zip include `.claude/...` and `.mcp.json` on both
platforms.

## 8. `scripts/Build-Linux.ps1`

Cross-builds the Linux server on a Windows PC, for `Package-Server.ps1 -Platform Linux`. Same
license header lines as §7. Stops at the first error.

| Part | Facts |
|---|---|
| Parameter | `-ZigPath` (optional): the path of a `zig` executable to use |
| Game check | refuse while a process named `romevi-game`, `romevi`, `larp`, `larp-mnk` or `larp-multiplayer` runs: `Close the running game before building the Linux server.` |
| PATH | for the build only, add the user's saved `Path` (from the user environment) to the session's (a terminal opened before the tools were installed has an older PATH), and, with `-ZigPath`, put that executable's folder (resolved to a full path) first. Restore the original PATH afterwards, also on failure |
| Tools | `zig` and `cargo-zigbuild` must be found; else stop |
| Build | in the repository root (the script folder's parent; return to the previous folder afterwards, also on failure): `cargo zigbuild --release --locked --target x86_64-unknown-linux-musl -p romevi-server --bin romevi-server`; a non-zero exit stops with `Linux server cross-build failed.` |
| Result | `target/x86_64-unknown-linux-musl/release/romevi-server`, where §7 looks for it |

## 9. `README.md`

The README is the owner's; these passages are to be written again at the placeholders.

### 9.1 Lines 5-6 (inside the first paragraph)

Line 4 ends "go around the map using the". Continue with: the resources the server's owner
adds. Then the fact: a server keeps its own world, characters, balances and resource databases
(in `db/`), apart from the players' single-player saves. Line 7 (the license key) follows.

### 9.2 Line 9 (first line of the second paragraph)

Fact: who may play online is controlled by ROME VI accounts together with a live launcher
session. Line 10 starts "between a game and its server goes over one encrypted QUIC
connection", so the new line must end with the word that starts that sentence ("Everything").

### 9.3 Lines 18-19 (end of the protocol paragraph)

Line 17 ends "...do not start, or stop with errors, and". Continue: their authors must update
them. Then the facts: no account, character, economy or world database has to be reset; shared
traffic and switching the character's model are not yet complete.

### 9.4 List items (lines 29-30, 43-44)

- `crates/romevi-server`: the dedicated server, with sign-in and resources.
- `crates/romevi-session`: the wire format both sides share, and the client's connection.
- a link to [Hosting](docs/HOSTING.md): configuration, persistence, modes and deployment.
- a link to [Moderation](docs/moderation.md): the administrator commands, which need an
  authenticated administrator.

### 9.5 Lines 48-50

Facts: the server validates movement strictly; these checks do not amount to complete
detection of a tampered client or of native weapons; the full character appearance has not
been verified; the client can open and close the native map; hiding the single-player
missions' blips online is still integration work. Line 51 (the shared world's population)
follows.

### 9.6 Lines 52-73: the "Build and run" section

A section headed "Build and run" before "## License", with:

- A command block: build with `cargo build --release --locked`; run the tests with
  `cargo test --release --locked`; write the starter files with
  `target/release/romevi-server init --directory .`; start the server with
  `target/release/romevi-server`.
- Before starting, put the server's license key into the generated `server.cfg`.
- A server needs one reachable UDP port (`endpoint_add_udp`); nothing listens on TCP. Players
  sign in through the launcher with their portal account; there is no shared password. A
  client and a server must speak the same protocol version.
- Where builds come from: the removed text pointed to a GitHub release (`v0.1.13`) of the early
  contributor's repository, which is out of date. State the current fact instead, as
  `docs/HOSTING.md` does: server builds for Windows and Linux are on the Downloads page of the
  ROME VI portal (`https://portal.romevi.net/downloads`). Keep the advice that deploying a new
  build must not overwrite existing account databases, world and economy databases, or the
  owner's configuration.
- Still unfinished on the client: native shared traffic and complete character appearance and
  model switching; a server that runs does not mean the whole native gameplay flow is ready.

## 10. `docs/HOSTING.md`

Blank lines removed at 2, 9, 11, 24, 41, 43, 48, 360, 690, 833, 836, 1437, 1472, 1477, 1481:
restore the normal spacing (one empty line between paragraphs, after the title and around
headings).

### 10.1 Lines 2-11: intro and the "Start a host" heading

After the title: one paragraph with these facts: ROME VI is a multiplayer mod with a single
mode, free roam; players join a server, up to its player limit, and roam the map using the
resources its owner adds; every server has its own world and player database; resources' Lua
runs on the host; joining players download only the files of resources' pages, while scripts,
their data files and databases stay on the server; a client's cached files are checked against
content hashes the server provides. Then the heading `## Start a host` (keep the exact heading
text: other pages may link to `#start-a-host`).

### 10.2 Line 18

Fact (after the `init` sentence of line 17): `init` leaves an existing `server.cfg` and
`permissions.cfg` untouched.

### 10.3 Lines 25-30

Facts: the example file listens on loopback until the owner changes `endpoint_add_udp`; the
server listens on that single UDP port and on nothing else (no TCP); the owner opens it in the
host's and the provider's firewall and forwards it on a router; an old `endpoint_add_tcp` line
is used as the UDP address when there is no `endpoint_add_udp` line, with a warning at start.
Then: playing online always needs a ROME VI portal account and a live launcher session; no
shared password is needed. Line 31 ("Players sign in on the portal ...") follows.

### 10.4 Lines 39-48

Facts: `romevi-server auth-key` prints the sign-in key (the launcher can also get it from the
server); run it only while the server is stopped. Registering an account never makes anyone an
administrator. Only one process can open an account database at a time; to run several servers,
give each its own folder (its own `server.cfg`, `resources` and `db`) and its own endpoint; each
signs players in through the portal, and a player's profile id is the same on all of them.
Line 49 (`sv_maxclients`) follows.

### 10.5 Lines 689-691

The heading `## Resources and configuration` (keep the exact text), then the fact: resources
to run are chosen with `ensure <name>` or `start <name>` lines.

### 10.6 Lines 776-778

Facts: when the server starts, `exec file.cfg` reads another file from the configuration
folder; a cycle of includes, an include that leaves the folder, or an unknown directive stops
the start with the file and line number. Then begin the next sentence so that it runs on into
line 779, which starts "allowed), `exec file.cfg` runs a file in server.cfg's folder line by
line as console commands": its opening says this is on the console, and from a resource's
`Command.Run` when `command.exec` is (allowed).

### 10.7 Lines 1436-1437, 1446-1447

The heading `## Persistence and shared world` (keep the exact text). After the database table:
back the `db` folder up while the server is stopped, or with a backup method that understands
SQLite; the world database holds the world's own identity and its clock and weather
configuration.

### 10.8 Lines 1473-1476

Facts: that the dedicated server builds is no proof that play in the game works; a weather hash
of zero means the game's own weather is left as it is (not configured); the native character
appearance and spawn, and hiding the single-player missions online, are also unfinished.

### 10.9 Lines 1484-1486 (first paragraph of "Discovery")

Facts: the portal runs the server list and hands out the launcher and the game; a licensed
server is listed through its license heartbeat; every server signs players in with their
portal account; characters and each server's economy stay separate per server.

## 11. `docs/moderation.md`

Lines 3-9 (who is an administrator; how players run commands through a resource) are the
owner's and stay.

- **Heading (lines 1-2):** the page's title, about moderating accounts.
- **The commands (lines 11-13)**, a list, with these exact command forms:
  - `/kick <player ID> [reason]`: ends that player's current connection; the account may come
    back through the launcher.
  - `/ban <player ID> [reason]`: stores a ban on the account in the host's account database,
    ends the current connection and revokes the account's launcher leases.
  - `/unban <account ID>`: removes the stored ban; the reply to a successful ban tells the
    administrator that account ID.
- **Line 15:** the host console takes the same commands without the slash; ordinary players
  cannot use them; a queued command is tied to the connection generations of the administrator
  and of the target, so after a reconnect an old command against that target no longer applies;
  administrators cannot ban their own account; the console can lift a ban.
- **Line 17:** neither the server's existing tickets nor new portal join tickets get past an
  account ban; characters, balances, inventories and single-player saves are kept; the joining
  game receives a typed removal or ban error, and the detailed reason stays in the server's
  moderation audit output.
- **Line 19:** account bans are enforced; bans by device fingerprint or IP address are not
  implemented and would not replace account authentication; these commands neither make a
  client trusted nor attest anything against cheating.

## 12. Checks

- `cargo metadata --locked` and `cargo check --workspace --locked` pass; `git diff Cargo.lock`
  is empty; `cargo test --workspace` passes.
- `pwsh -File scripts/Package-Server.ps1 -Platform Windows` after a release build produces a
  folder and zip with the layout of §7 (`manifest.json` lists every other file with correct
  sizes and hashes; `protocol` equals `romevi_session::VERSION`).
- `python scripts/check-licenses.py` passes (license headers of the new scripts).
- The docs read as one text around each rewritten passage; the rewritten headings keep their exact
  text, so links to `#start-a-host`, `#resources-and-configuration` and
  `#persistence-and-shared-world` keep working.
