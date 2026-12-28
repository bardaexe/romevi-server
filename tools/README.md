# Tools

## skills

Skills for AI assistants (Claude Code): copy a folder into `.claude/skills/` of the folder you
work in; the server package has them there already. `mcp.json` connects the assistant to the
ROME VI docs MCP server, which answers from the same reference as the docs site's pages
(https://docs.romevi.net).

- `skills/romevi-resources`: writes ROME VI resources in the scripting API: a `manifest.toml`
  that lists the scripts, and server scripts made of the API's classes, groups and hooks
  (`Player.OnSpawned(function(player) ... end)`), natives run in a player's game
  (`player.Native.<Domain>.<NAME>(...)`), in-game functions and pages.
- `skills/port-fivem-resource`: ports a resource written for another platform to this API,
  call by call, and lists what has no equivalent.

## server-mcp

`romevi-server-mcp.mjs` is an MCP server (plain Node, no dependencies) that lets an AI assistant
drive a development server on this PC: it runs the server as its child and types into its
console, reads the log, lists players and resources and starts, stops or restarts a resource. It
opens no network port. Use: `node server-mcp/romevi-server-mcp.mjs --server <romevi-server>
[--dir <folder>] [--config <file.toml>] [--start]`; tests: `node --test server-mcp/test/`. The
docs site's page "Driving a dev server from an AI assistant" covers the rest. The server
package ships it (without the tests) in its `tools/server-mcp/` folder.

## vscode

The VS Code extension for resources: completion and checking of the API and the natives from
the reference (`docs/api`), the manifest's keys, and snippets. See `vscode/README.md`.

## clothing-names

Reads the game's clothing item names and their hashes out of a memory dump of the game taken
on your own machine; see `clothing-names/README.md`.

## framework-re

Scripts used to study the previous, source-less client DLL; see `docs/framework/README.md`.

## natives

`generate.py` builds the natives table, `crates/romevi-natives/data/natives.tsv`, and the native
pages in `docs/natives/`; `natives/NOTICE.md` says where the table comes from and how to make it
again.

## every-style

`generate.py` builds the game side's tables of which street person brings each style and which
3D models exist for both bodies
(`crates/romevi-game/src/every_style/data/`), from a checkout of ExtendedShops
(https://github.com/iMex6K/ExtendedShops, GPL-3.0) at commit `1e21ca9e`:
`python tools/every-style/generate.py <ExtendedShops checkout>`. What it writes is GPL, in the
GPL paths of the root `LICENSE`.

## unlocks

`generate.py` builds the table of which kind of item each of the game's unlock ids stands for
(`crates/romevi-natives/data/unlock-kinds.bin`) from the docs site's catalog and
`unlocks/more-items.txt`: `python tools/unlocks/generate.py <romevi-docs>/content/catalog/catalog.json`
(`--check` compares instead of writing). Tests: `python -m unittest discover tools/unlocks`.
