# ROME VI for VS Code

Write ROME VI resources with the editor knowing the platform: which globals each script has,
what the manifest and `server.toml` accept, and every game native. Scripts are
[Pluto](https://pluto-lang.org/) 0.14, in `.pluto` and `.lua` files alike. Everything comes from the
server's own generated reference (`docs/api/romevi-api.json` and its LuaLS definition files),
so the editor says what the server would say.

## Features

### Pluto, highlighted and checked

```lua
class Garage
    function __construct(name)
        self.name = name
        self.cars = {}
    end

    function describe()
        return $"{self.name} holds {#self.cars} cars"
    end
end

local garage = new Garage("Docks")
print(garage:describe())
```

- `.pluto` and `.lua` files are both highlighted as Pluto, with Pluto's own grammar. That holds
  for every `.lua` file while the extension is enabled; in a plain Lua file the visible
  difference is a variable named `class` or `new` in a keyword's colour.
- Syntax errors and warnings come from Pluto's own parser, as you type, marked
  `ROME VI (Pluto 0.14.0)`. It knows the resource's `compatible_mode`, compiles a script and
  never runs it, and works in trusted workspaces only. It reads every script of a resource and
  every `.pluto` file; a `.lua` file outside a resource is left alone.
- Pluto's own VS Code extension is not needed beside this one.

### IntelliSense for each kind of script

Completion, signatures and hover docs (with examples) come from the
[Lua extension](https://marketplace.visualstudio.com/items?itemName=sumneko.lua) (LuaLS), which
the extension offers to install. Each kind of script gets its own globals:

| Where | Globals |
| --- | --- |
| A resource's scripts (`scripts` in its manifest) | the server's: the API's classes and groups (`Player`, `Vehicle`, `Bucket`, `Http`...), `print`, `require` and Lua's own |
| The body of `InGameFunction(function(...) ... end)` or `InGameFunction(\|...\| -> ...)` | the game's: `Native`, `Thread.Wait`, `Timer.Now`, `Key`, `Nui`, `Server.Report`, `Server.OnMessage`, `Json`, `Hash`, the vectors, `Resource.Name` |

Natives are classes by domain: completion after `Native.Ped.` (in a game) or
`player.Native.Ped.` and `player.Native.Await.Ped.` (on the server) lists that domain's natives,
each with its signature and how its name is known (traced, corroborated, guessed...).

Which file is which comes from the resource's manifest. On top of LuaLS the extension
reports what it cannot: a server name used where the game runs the code, and a bare native name
(`GET_ENTITY_HEALTH(...)`), with the form to write instead: `Native.Entity.GET_ENTITY_HEALTH(...)`
in an in-game function, `player.Native.Entity.GET_ENTITY_HEALTH(...)` on the server.

### The manifest

`manifest.pluto`, or `manifest.lua`:

- Completion of every key, with its docs; inside a list, completion of the resource's files.
- Hover on each key.
- The server's checks as you type: unknown keys (with the key you probably meant, and for a key
  that is no more what to write instead, as the server says it), files that do not exist (and
  names that differ only in case), `ui_sites` rules (https only, no addresses or local names,
  at most 32), paths and patterns the server refuses, `compatible_mode` values other than `'on'`
  and `'off'`, a script listed both as `.pluto` and `.lua`, and a folder with both manifests.

### server.toml

- `server.toml` and the files beside it are TOML, checked and completed from the server's own schema
  by [Even Better TOML](https://marketplace.visualstudio.com/items?itemName=tamasfe.even-better-toml)
  (installed with this extension): every table and key with its description, range and default,
  unknown keys and wrong values marked. Keep the first line of each file
  (`#:schema https://docs.romevi.net/schema/server.json`): it is what names the schema.
- What a schema cannot know: resources and `[category]` folders in `start` that are not in
  `resources/` (with the name you probably meant), names two folders share, and files of `include`
  that are not there. Their names complete inside the quotes.

### Natives

- Hover on a native name shows its docs and examples; Ctrl+click opens its page
  (`romevi.docs.nativeUrl`).

### Snippets

`romevi-manifest` (a manifest), `romevi-server` (a server script), `romevi-hook` (a hook's
handler), `romevi-command` (a command), `romevi-ingame` (an in-game function with its task),
`romevi-native` (a native run in a player's game from the server), `romevi-class`,
`romevi-switch`, `romevi-enum` and `romevi-lambda` (Pluto's forms), `romevi-page` (a page:
`ui_page` in the manifest, or the HTML with the page's `Nui`), and `romevi-server-toml`,
`romevi-admin` and `romevi-ace` for `server.toml` and `permissions.toml`.

### Commands

- **ROME VI: New Resource**: a resource folder with `manifest.pluto` and `server.pluto`, and a
  page if you want one (also in the Explorer's context menu). In a git repository it offers to
  add the line that makes GitHub colour `.pluto` files.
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
them; the extension asks before writing them. It also writes what LuaLS needs for Pluto:
`files.associations` (`*.pluto` is language `lua`), `Lua.runtime.version`, `Lua.runtime.path`,
`Lua.runtime.nonstandardSymbol` and `Lua.runtime.builtin` (no `io`, `debug` and `package`).

LuaLS reads Lua, not Pluto. The plugin hands it Pluto's expressions as Lua of the same shape,
and Pluto's statements (`class`, `switch`, `enum`...) as plain blocks, and keeps LuaLS's syntax
errors out of files that use them. So types inside a class body are approximate.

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

## Development

In `tools/vscode` of a romevi-server checkout, with Node 20 or newer:

```text
npm install
npm run sync        # copy docs/api into data/api
npm test            # typecheck and unit tests; data.test fails when data/api is stale
npm run test:host   # the extension in a downloaded VS Code
npm run package     # romevi-<version>.vsix
```

`LUALS=<path to lua-language-server> npm test` also runs LuaLS itself on the shipped examples
with the library and plugin.

## Credits

| Project | License | What is used |
| --- | --- | --- |
| [Even Better TOML](https://github.com/tamasfe/taplo) (Taplo) | MIT | The extension this one depends on for TOML files; not part of the package |
| [Pluto Syntax Highlighting](https://github.com/PlutoLang/Syntax-Highlighting) by PlutoLang.org, Ryan Starrett and Sainan | MIT | The Pluto grammar and the indentation rules (`syntaxes/pluto/`, with its license) |
| [libpluto](https://github.com/PlutoLang/libpluto-js) 0.14.0 by PlutoLang.org | MIT | Pluto's parser as WebAssembly, for the syntax check (`dist/`, with its license) |
