# Changelog

## 0.3.0

- The server's console: sign in over RCON, run commands, follow the log, and restart a resource when one of
  its files is saved (`romevi.rcon.restartOnSave`, off by default). The password is only in VS Code's secret storage.
- Scripts are held against the API while you type: names it does not have, calls on the wrong side, arguments that
  are missing, too many or of another kind, and natives a domain does not have.
- `mods.toml`: a mod's `path` that is not there is marked.

## 0.2.0

ROME VI's scripts are Pluto 0.14.

- `.lua` files are highlighted with Pluto's own grammar; lines are indented after `class`, `enum` and `switch`.
- Syntax errors and warnings from Pluto's own parser, as the server compiles the script, with the
  resource's `compatible_mode`. Scripts are never run, and only trusted workspaces are checked. A
  script of any size a server takes is checked, and one that could not be checked says so.
- Scripts and maps end in `.lua`: any other extension there is an error, as on the server.
- Checks of `maps`.
- A native's parameter that takes flags or one of a fixed set of values completes with the list of
  them, each with its name.
- LuaLS reads Pluto's expressions, and no longer marks Pluto's statements as syntax errors. A
  workspace set up by an earlier version gets the new settings by itself.
- In-game functions may be lambdas: `InGameFunction(|ped| -> ...)`.
- Snippets for a class, a switch, an enum and a lambda. New Resource writes `manifest.toml` and
  `server.lua`.

A resource's manifest is `manifest.toml`:

- It completes, explains and checks itself from the manifest's schema, through the Even Better TOML
  extension. The files its lists name complete and are looked for, and paths, names and sites are checked
  by the server's rules.
- A key that is no more says what to write instead, and a key below a table's line where to put it.
- Snippets for a manifest, its page, its permissions and its data files.
- A `manifest.lua` is not read by the extension: the server still starts such a resource for one release
  and shows the finished `manifest.toml`.

The server's configuration is TOML (romevi-api schema 4):

- `server.toml`, `permissions.toml` and `secrets.toml` complete, explain and check themselves from the
  server's schema, through the Even Better TOML extension, which is installed with this one.
- Resources, `[category]` folders and included files that are not there are marked, and their names
  complete.
- Snippets `romevi-server-toml`, `romevi-admin` and `romevi-ace` for TOML. The `.cfg` language and its
  setting `romevi.cfg.detect` are gone.

Also new, for romevi-api schema 3 (protocol 19, game build 1.0.2.1): the scripting API of classes, groups
and hooks.

- Schema 3 has no events: scripts hear the server through hooks only, so Open Docs and Go to
  Docs no longer list or find event names.

- The server's globals are the API's classes and groups; an in-game function body has the
  game's (`Native`, `Thread.Wait`, `Key`, `Nui`, `Server.Report`...).
- Natives are classes by domain: `Native.<Domain>.<NAME>` in a game, `player.Native.<Domain>`
  and `player.Native.Await.<Domain>` on the server. A bare native name is pointed at the form
  to write.
- manifest.lua: the eight keys (`scripts`, `files`, `dependencies`, `ui_page`, `ui_sites`,
  `description`, `author`, `version`); a key that is no more says what to write instead.
- Snippets: `romevi-manifest`, `romevi-server`, `romevi-hook`, `romevi-command`, `romevi-ingame`,
  `romevi-native`, `romevi-page`.
- server.cfg and the console share one command table: the console's `hostname` and `maxclients`
  are `sv_hostname` and `sv_maxclients`, as in server.cfg, and `voice_radius` is
  `set voice_radius`. `sv_hostname` and `sv_maxclients` are both server.cfg lines and console
  commands now, so their hover and completion show both. ACE completion offers
  `command.sv_hostname` and `command.sv_maxclients` (no more `command.hostname`,
  `command.maxclients` or `command.voice_radius`; the voice radius is `command.set`).

## 0.1.0

The first version, on romevi-api schema 1 (protocol 15, game build 1.0.2.1).

- Lua IntelliSense through LuaLS with each kind of script's own globals: server scripts and
  in-game function bodies, from the resource's manifest.
- Checks LuaLS cannot make: server functions in in-game code, natives called directly from
  server scripts, unknown native names.
- manifest.lua: key completion and hover, file completion, and the server's checks.
- server.cfg: a language, completion with argument hints, hover, and the server's checks,
  resources and `[categories]` included.
- Natives: completion with signatures and how each name is known, hover and links to the docs.
- Snippets, and the commands New Resource, Open Docs for Symbol and Regenerate Definitions.
