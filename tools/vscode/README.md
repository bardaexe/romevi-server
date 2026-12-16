# ROME VI for VS Code

Write ROME VI resources with the editor knowing the platform: which globals each script has,
what `manifest.lua` and `server.cfg` accept, and every game native. Everything comes from the
server's own generated reference (`docs/api/romevi-api.json` and its LuaLS definition files),
so the editor says what the server would say.

## Features

### Lua IntelliSense for each kind of script

Completion, signatures and hover docs (with examples) come from the
[Lua extension](https://marketplace.visualstudio.com/items?itemName=sumneko.lua) (LuaLS), which
the extension offers to install. Each kind of script gets its own globals:

| Where | Globals |
| --- | --- |
| A resource's scripts (`scripts` in its manifest) | the server's: the API's classes and groups (`Player`, `Vehicle`, `Bucket`, `Http`...), `print`, `require` and Lua's own |
| The body of `InGameFunction(function(...) ... end)` | the game's: `Native`, `Thread.Wait`, `Timer.Now`, `Key`, `Nui`, `Server.Report`, `Server.OnMessage`, `Json`, `Hash`, the vectors, `Resource.Name` |

Natives are classes by domain: completion after `Native.Ped.` (in a game) or
`player.Native.Ped.` and `player.Native.Await.Ped.` (on the server) lists that domain's natives,
each with its signature and how its name is known (traced, corroborated, guessed...).

Which file is which comes from the resource's `manifest.lua`. On top of LuaLS the extension
reports what it cannot: a server name used where the game runs the code, and a bare native name
(`GET_ENTITY_HEALTH(...)`), with the form to write instead: `Native.Entity.GET_ENTITY_HEALTH(...)`
in an in-game function, `player.Native.Entity.GET_ENTITY_HEALTH(...)` on the server.

### manifest.lua

- Completion of every key, with its docs; inside a list, completion of the resource's files.
- Hover on each key.
- The server's checks as you type: unknown keys (with the key you probably meant, and for a key
  that is no more what to write instead, as the server says it), files that do not exist (and
  names that differ only in case), `ui_sites` rules (https only, no addresses or local names,
  at most 32), paths and patterns the server refuses.

### server.cfg

- Its own language with highlighting, for `server.cfg` and every other `.cfg` file of a server
  folder (one with `server.cfg` or a `resources` folder).
- Completion of commands and settings, of setting values, resources, `[categories]`,
  principals and ACE objects, with argument hints as you type.
- Hover with the description, default, range and whether a change applies live.
- Checks: unknown commands (and console commands that are not server.cfg lines), values out of
  range or of the wrong kind, settings that no longer exist or are ignored, unknown resources in
  `ensure`/`start` (found in `resources/` and its `[category]` folders), and `ensure [category]`.

### Natives

- Hover on a native name shows its docs and examples; Ctrl+click opens its page
  (`romevi.docs.nativeUrl`).

### Snippets

`romevi-manifest` (a manifest), `romevi-server` (a server script), `romevi-hook` (a hook's
handler), `romevi-command` (a command), `romevi-ingame` (an in-game function with its task),
`romevi-native` (a native run in a player's game from the server), `romevi-page` (a page:
`ui_page` in the manifest, or the HTML with the page's `Nui`), and `romevi-server-cfg`,
`romevi-admin` and `romevi-ace` for server.cfg.

### Commands

- **ROME VI: New Resource**: a resource folder with its manifest and server script, and a page
  if you want one (also in the Explorer's context menu).
- **ROME VI: Open Docs for Symbol**: the docs of the class, member, hook, native, command,
  setting or manifest key under the cursor, or a search of all of them.
- **ROME VI: Regenerate Definitions**: runs `cargo run -p romevi-api` in a romevi-server
  checkout (`romevi.serverCheckout`) and uses what it makes; **Use Bundled Definitions** goes
  back.
- **ROME VI: Set Up Lua IntelliSense** / **Remove Lua IntelliSense Setup from Workspace**.

## How the per-script globals work

LuaLS gives every file of a workspace the same globals. So the extension installs, in its
global storage, a LuaLS library in which only the server's globals are globals; the in-game
globals are fields of an environment table (`_INGAME`). A small LuaLS plugin then starts each
in-game function body with `local _ENV = _INGAME;`, for LuaLS's analysis only (files are never
changed). The workspace settings `Lua.workspace.library` and `Lua.runtime.plugin` point at
them; the extension asks before writing them.

What this means in practice:

- LuaLS asks once to trust the plugin. Its path stays the same across updates.
- Hover, signatures, go to definition and type checks work everywhere. Inside an in-game body
  LuaLS's own completion of bare names would list the server's globals, so the extension
  completes those names itself (the game's globals) and checks them.
- The settings hold an absolute path to your global storage: commit `.vscode/settings.json`
  only if everyone on the team uses this extension, or keep the setup per machine.

## Settings

| Setting | What it does |
| --- | --- |
| `romevi.docs.nativeUrl` | A native's page; `{name}` is its name. |
| `romevi.docs.referenceUrl` | A reference entry's page; `{kind}` and `{name}`. |
| `romevi.serverCheckout` | The romevi-server checkout for Regenerate Definitions. |
| `romevi.lua.setup` | `ask`, `always` or `never` set up LuaLS in workspaces with resources. |
| `romevi.lua.diagnostics` | The extension's own Lua checks. |
| `romevi.cfg.detect` | Open every `.cfg` of a server folder as server.cfg. |

## Development

In `tools/vscode` of a romevi-server checkout, with Node 20 or newer:

```text
npm install
npm run sync        # copy docs/api into data/api (and remake the server.cfg grammar)
npm test            # typecheck and unit tests; data.test fails when data/api is stale
npm run test:host   # the extension in a downloaded VS Code
npm run package     # romevi-<version>.vsix
```

`LUALS=<path to lua-language-server> npm test` also runs LuaLS itself on the shipped examples
with the library and plugin.

## License

The extension is free software under the GNU General Public License, version 3 or later
(`LICENSE`), like the rest of ROME VI. The native definitions in `data/api/lua/natives.lua`
(and the natives in `data/api/romevi-api.json`) are made from "NativeDB for Xbox build 1.0.2.1,
ScriptHook VI contributors" (CC BY 4.0, https://creativecommons.org/licenses/by/4.0/), changed
by ROME VI: reduced to the columns the editor needs, with names added from VISE and
gta6-hash-database (MIT License). The names "ROME VI" and "Rage Online Modding Engine VI" and the
extension's icon are not covered by the GPL.
