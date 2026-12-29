# Working on romevi-server: a guide for contributors and coding agents

This file is for everyone who changes this repository, people and AI coding agents alike. It says
how work is done here so a change arrives ready to merge. [CONTRIBUTING.md](CONTRIBUTING.md) has
the license terms and the contributor agreement, and
[docs/design/ARCHITECTURE.md](docs/design/ARCHITECTURE.md) is the full rule book for where code
goes. This file follows both.

**Agents:** read this file, CONTRIBUTING.md and ARCHITECTURE.md before your first edit. If a
request conflicts with a hard rule, the rule wins: stop and say so in your answer.

## What is here

| Path | What |
|---|---|
| `crates/romevi-server/` | The dedicated server: `config/`, `store/`, `world/` (the rules), `identity/`, `portal/`, `resources/` (the script host), `net/`, `console/`, `app/` |
| `crates/romevi-session/` | The protocol as plain types and codecs (no sockets, threads or statics; uses no other crate of ours) |
| `crates/romevi-link/`, `romevi-quic/` | The protocol over QUIC, and the QUIC transport |
| `crates/romevi-natives/` | The natives table (`data/natives.tsv`), argument checks, call layout |
| `crates/romevi-script/` | The script runtime (Pluto) and the script API's classes (`src/api/<class>.lua`, `.api.toml`, `.examples.toml`) |
| `crates/romevi-client/`, `romevi-game/`, `romevi-abi/`, `romevi-prompts/` | The in-game framework DLL, game knowledge, the runtime contract, key prompts (GPL) |
| `crates/romevi-script-plugin/`, `romevi-script-loader/` | The in-game script DLL and its loader |
| `crates/romevi-nui/` | The page host for resources' pages |
| `crates/romevi-api/` | Generates the reference (`docs/api/`) from the code |
| `crates/romevi-voice/` | Proximity voice |
| `crates/romevi-guard-api/` | The interface to the anti-cheat (a separate program, not in this repository) and its stub (MIT) |
| `docs/site/` | The guides published on the docs site (synced to romevi-docs) |
| `docs/design/` | Design notes: ARCHITECTURE, SCRIPT-API, GAME-NETWORK, SERVER-AUTHORITY and others |
| `scripts/` | Checks (`check-licenses.py`, `check-layers.py`, `check-sizes.py`, `check-packaging.py`, `pins.py`, `check-tests.py`, `rustscan.py` under them), license map, release scripts |
| `tools/` | The editor extension (`vscode/`) and the AI skills (`skills/`) |
| `examples/` | Example resources (MIT) |

## Hard rules

1. **No game content, no secrets, no personal data.** No game files, dumps, decoded game scripts,
   license keys, account files, tokens, `secrets.toml` with a real key, names, emails or home-folder
   paths in commits, logs, tests or docs. Look at `git diff --staged` before every commit.
2. **Licenses follow the path** (`LICENSE`, `scripts/license-map.toml`). Code ported from a GPL
   project goes only into the GPL paths, with its notice and a `NOTICE.md` row. GPL files
   stay in their GPL path and under their license; they may be edited where a fix needs it, with
   the change noted in the file's header. Code taken from another project is
   adapted to this codebase and its conventions (our modules, layers, names, wire and script
   API), never pasted in as it was. A new file starts with its path's
   header: `python scripts/check-licenses.py --fix` writes it (`LicenseRef-ROMEVI-1.0` by
   default; MIT for examples and API files, CC-BY-4.0 for the natives table).
3. **Never translate GTA V hashes or names** (weapons, vehicles, objects, animations) to this
   game's. Use the natives table and the docs' catalog, or say the name still needs finding.
4. **The script API is ROME VI's own**: classes, groups and hooks (`docs/design/SCRIPT-API.md`),
   no compatibility layer for other platforms. Shipped text (code, comments, messages, docs)
   names no other multiplayer platform; only the porting guides (`docs/PORTING.md`,
   `docs/site/developers/porting.md` and `porting-*.md` beside it) and the porting skill in
   `tools/skills/` do. The API has no
   method that only runs one native in one player's game: scripts call that native themselves
   (`player.Native`). A method may wrap a native when it does more than that call: the server
   stores, decides, syncs or re-applies something, or the method does work a single native
   doesn't (several natives, checks, a give-back when the resource stops).
5. **Every server setting is a key of `server.toml`**, declared once as a `Setting` with its console
   name and its place in the file (`Place`). Reuse an existing name before adding one
   (`sv_maxclients`, `sv_hostname`, `voice_radius`).
6. **Don't touch the workflows, the release scripts or the license files** unless the owner asked
   for exactly that change.

## Where code goes

- One subject per folder, one job per file, one step per function. Keep unrelated parts apart:
  no reaching across features. ARCHITECTURE.md lists each crate's and module's allowed uses.
- **Layers** (`scripts/layers/<crate>.toml`, `check-layers.py`): a module uses only the layers
  below it. The world's rules (`world/`) take the time as an argument and return decisions; they
  never lock, send, or read the clock. Call them as `hub.world(...)` then `hub.dispatch(...)`.
- **Sizes** (`scripts/sizes/<crate>.toml`, `check-sizes.py`): a source file aims at 150 to 350
  code lines (limit 500), a function at up to 40 (limit 70). The `[known]` and exception lists
  only shrink: fix a new violation, never record it. `--prune` removes entries that no longer
  occur.
- **No magic numbers.** A number whose meaning isn't obvious becomes a named constant with a doc
  comment (for offsets, hashes and native addresses, also where it comes from). 0, 1, clear
  indexes and loop steps stay.
- **No cryptic short names.** Never bind a path or value to a short name to save typing (not
  `let d = rust.machine.defines;`, not `use x as D`). Plain `use` imports are fine.
- **A commit moves code or changes it, never both** ("Move: ..." / "Edit: ...").
- **In-game code is pinned** (`pins.py`, `docs/design/refactor/pins/`): natives per function, the
  frame's order, game constants, exports, `unsafe` blocks, statics, the wire, and the keys of `server.toml`.
  A pin that changes on purpose is rewritten with `python scripts/pins.py --write` in the same
  commit, and the message says why. Never change a number in `romevi-game` without a reason you
  can show.
- **How to add** a class, a setting, a console command, an order to a game, a framework native
  call or a crate: follow ARCHITECTURE.md's "How to add" exactly.
- **The wire:** a game and a server talk only on equal protocol versions. A change to what goes
  over the network raises `romevi_session::VERSION` and rewrites the wire pin.

## Build, test, check

`rust-toolchain.toml` pins the compiler (rustup installs it). Windows with the MSVC build tools.

```
cargo fmt --all                     # whole crates, then `cargo fmt --all --check` is clean
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run -p romevi-api --locked -- --check
python scripts/check-licenses.py
python scripts/check-layers.py
python scripts/check-sizes.py
python scripts/check-packaging.py
python tools/pterodactyl/check-egg.py
python tools/amp/check-template.py
python scripts/pins.py --check
```

- Builds: `cargo build --release --locked -p romevi-server --bin romevi-server`; the in-game DLLs
  `-p romevi-client -p romevi-script-plugin`; the page host `-p romevi-nui --features engine`.
- While working, test one crate (`-p <crate>`); run the whole workspace once before you finish.
- **Tests never depend on timing** (no sleeps to wait, no stopwatch asserts: pass the clock in)
  and stay portable to Linux (the server ships for Linux too).
- Write the test first when the code can run without the game. A bug fix brings a test that
  fails before it and passes after.
- Code that runs only in the game can't be tested in CI: say what you checked in the game and
  what you did not. "Built" and "unit-tested" are not "tested in the game".

## Docs and the reference

- A change to the script API, a setting, a command or a guide is documented in the same work:
  the guide in `docs/site/`, the reference regenerated with `cargo run -p romevi-api` (then
  `npm run sync` and `npm test` in `tools/vscode`). A rename that resource authors or server owners notice goes
  in the migration page, `docs/site/developers/migrating.md`.
- The docs site stands on its own: a page never sends readers to a repository file (`docs/...`,
  a README, a source file). Write the explanation into the page.
- romevi-docs is synced from this repo with its `scripts/sync-docs.py`, never edited by hand
  there.

## Git

- Small changes go straight on `main`. Use a branch (and a worktree) only for a multi-phase plan
  or for agents working in parallel.
- Commit everything you change, in focused commits whose message says what and why. Leave other
  people's uncommitted files alone. Outside contributors sign off (CONTRIBUTING.md).
- **Push only when the owner asks.** A push to `main` that touches the server's paths builds and
  publishes a server release (`.github/workflows/release.yml`). If the owner wants a push that
  must not release, the commit message carries `[skip ci]`. The workflows also make the GitHub releases
  (`server-build-*`, `mod-v*`; `scripts/github-release.py`): none is made by hand.

## Patch notes

Players and server owners read the patch notes of every release, and the notes come from the
commit messages (`scripts/release-notes.py` gathers them). Every commit's message ends, before
its trailers, with its own notes:

```
Patch notes:
- Fixed: Other players' grenades, launchers and stun guns no longer show bullets.
- Under the hood: The server package keeps a resource's empty folders.
```

- One line per change, each starting with its group: **New** (something players or server
  owners could not do before), **Improved** (something that works better), **Fixed** (something
  that was broken) or **Under the hood** (build, tests, tooling, code cleanup and other internal
  work).
- Plain English for players and server owners: what changed for them, not how. No file or
  function names, commit hashes, links or internal code names. Each line is a full sentence.
- Cover every change, however small or internal: internal work goes under Under the hood. A
  commit without notes is listed by its subject under Under the hood, so write them.
- `Patch notes: none` only on a commit that changes nothing a release ships, such as one that
  only starts or skips a CI run. Commits that change no file are left out on their own.
- Commits that make one change together may carry the same line: a release lists it once. A
  merge commit carries no notes: the commits it brings in do.

## For AI agents

- Read the files you change and the tests beside them first. Search for every caller before you
  change a signature.
- Don't guess offsets, natives or game behaviour. If the code, the docs or the natives table
  don't say it, write that it needs checking in the game.
- Run the checks yourself and report their real summary lines. Say what you could not run.
- Keep the diff to what was asked; put other ideas in your report, not in the code.
- Open design questions go to the owner first. Once the owner has decided, Opus 5.6
  researches, writes the plan and carries it out right after, with no second approval. While
  working, don't stop to ask what you can decide sensibly: decide, and list the decisions in your
  report.
- Subagents: as many as help, one per coherent piece of work (a repository, a feature, a research
  topic), never one per file. Agents working in parallel each get their own worktree, branch and
  `CARGO_TARGET_DIR`; the coordinating agent merges.
- Keep parallel builds few and cap their jobs (`-j`): the machine is shared. Bulk repetitive
  content (such as native examples) goes to a cheaper model, and its output is reviewed.
- An agent that only runs tests or checks and reports the result uses a light model (Sonnet, low
  effort); judging a failure and fixing it stays with Opus.
- Check long-running subagents regularly; resume work a usage limit stopped once it resets.
- Stop only processes you started. Never run a server with a real license key. Never read or
  print secrets (license keys, account files, tokens, `.env` files).
- No time estimates in plans or reports.
- **Plans, research notes and work logs are temporary.** When the work one describes is finished
  and merged, delete it in the same work; move what still holds into the lasting docs first.
  Never leave a finished plan behind, and never keep one "for history": git has it.
