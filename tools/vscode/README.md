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
| Server scripts (`server_scripts`, `shared_scripts`) | the server's |
| The body of `InGameFunction(function(...) ... end)` | the game's (`Report`, `OnMessage`, `IsKeyDown`...) and the natives |
| Legacy client scripts (`client_scripts` with `legacy_client_scripts 'yes'`) | the legacy client's and the natives |

Which file is which comes from the resource's `manifest.lua`. On top of LuaLS the extension
reports what it cannot: a server function used where the game runs the code, a native called
directly from a server script (with the `InvokeNative(player, ...)` form to use), and native
names that do not exist.

### manifest.lua

- Completion of every key, with its docs; inside a list, completion of the resource's files.
- Hover on each key.
- The server's checks as you type: unknown keys (with the key you probably meant), FiveM keys
  that are ignored and why, files that do not exist (and names that differ only in case),
  `client_scripts` without `legacy_client_scripts 'yes'`, `ui_sites` rules (https only, no
  addresses or local names, at most 32), paths and patterns the server refuses.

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

- Inside `InvokeNative(player, '...')`, `AwaitNative(player, '...')` and
  `Citizen.InvokeNative('...')`: completion of every native with its signature and how its name
  is known (traced, corroborated, guessed...), then parameter hints for the rest of the call.
- Hover on a native name shows its docs and examples; Ctrl+click opens its page
  (`romevi.docs.nativeUrl`).

### Snippets

`romevi-manifest` and `romevi-server` (a new resource), `romevi-event` (an event handler),
`romevi-command` (a command), `romevi-ingame` (an in-game function with its task),
`romevi-native` (a native call from the server), `romevi-page` (a page: `ui_page` in the
manifest, or the HTML), and `romevi-server-cfg` (a server.cfg to start from).

### Commands

- **ROME VI: New Resource**: a resource folder with its manifest and server script, and a page
  if you want one (also in the Explorer's context menu).
- **ROME VI: Open Docs for Symbol**: the docs of the native, function, event, command, setting
  or manifest key under the cursor, or a search of all of them.
- **ROME VI: Regenerate Definitions**: runs `cargo run -p romevi-api` in a romevi-server
  checkout (`romevi.serverCheckout`) and uses what it makes; **Use Bundled Definitions** goes
  back.
- **ROME VI: Set Up Lua IntelliSense** / **Remove Lua IntelliSense Setup from Workspace**.

## How the per-script globals work

LuaLS gives every file of a workspace the same globals. So the extension installs, in its
global storage, a LuaLS library in which only the server's globals are globals; the in-game,
legacy and native globals are fields of environment tables (`_INGAME`, `_LEGACY`,
`_NATIVES`). A small LuaLS plugin then starts each in-game function body with
`local _ENV = _INGAME;` and each legacy client script with `local _ENV = _LEGACY;`, for LuaLS's
analysis only (files are never changed). The workspace settings `Lua.workspace.library` and
`Lua.runtime.plugin` point at them; the extension asks before writing them.

What this means in practice:

- LuaLS asks once to trust the plugin. Its path stays the same across updates.
- Hover, signatures, go to definition and type checks work everywhere. Inside an in-game body
  or a legacy script LuaLS's own completion of bare names would list the server's globals, so
  the extension completes those names itself (the game's globals and natives) and checks them.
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
