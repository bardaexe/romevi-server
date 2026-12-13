---
title: Resources
description: Where resources live, category folders, and the ensure, start, stop, restart, refresh and exec commands.
audience: owners
order: 4
section: Configuration
---

# Resources

A **resource** is a folder of Lua scripts (and sometimes a web page) that adds something to
your server: a chat, spawn points, a job, a game mode. The server itself does almost nothing
without them. This page shows where they go and how to start and stop them.

## Where resources go

Resources live in the `resources` folder beside `server.cfg`. Each resource is a folder with a
`manifest.lua` in it:

```text
resources/
  chat/
    manifest.lua
    server.lua
    ui/index.html
  spawn/
    manifest.lua
    server.lua
```

A resource is named after its folder: the folder `chat` is the resource `chat`.

## Category folders

As on FiveM, you can group resources in **category folders**. A folder whose name is in
square brackets is not a resource; it holds resources. Categories can hold categories.

```text
resources/
  [core]/
    spawn/          ensure spawn
    chat/
  [gameplay]/
    [jobs]/
      taxi/         ensure taxi
    shops/
  loading/          ensure loading
```

- A resource keeps its own name wherever it is: `ensure taxi`, never
  `ensure [gameplay]/[jobs]/taxi`.
- So two folders with the same name anywhere in `resources` are refused, and the server
  names both until you rename one.
- `ensure [core]` starts every resource inside `[core]`, nested categories included, in
  dependency order. `start`, `stop` and `restart` work on categories too.
- Two categories with the same name (`[a]/[misc]` and `[b]/[misc]`) count as one.
- A category that does not exist is an error that names it.

The server package ships its examples in `resources/[examples]`. They do not start unless you
`ensure` them.

## Starting resources at boot

List them in `server.cfg`. They start in that order, each after the resources it depends on:

```cfg
ensure [core]
ensure chat
ensure nui-demo
```

`server.cfg` is the only start list. A server with no `ensure` lines starts with no
resources.

## The resource commands

These work on the console while the server runs. Each takes a resource or a `[category]`.

| Command | What it does |
| --- | --- |
| [`ensure name`](ref:command/ensure) | Start it, or restart it if it runs |
| [`start name`](ref:command/start) | Start it. Refused if it already runs |
| [`stop name`](ref:command/stop) | Stop it. Refused while another running resource depends on it |
| [`restart name`](ref:command/restart) | Stop it, then start it from its files |
| [`refresh`](ref:command/refresh) | Look for new and changed resource folders, and restart every running resource from its files |
| [`resources`](ref:command/resources) | List every resource: running, stopped, or why it failed |
| [`exec file.cfg`](ref:command/exec) | Run a .cfg file's lines as console commands |

A few things to know:

- New folders are found without a restart: `ensure newthing` works as soon as the folder
  is there. **Tab** on the console completes resource and category names.
- `refresh` is stronger than FiveM's: it restarts every running resource, not only new ones.
- `stop [gameplay]` stops dependants first. A resource that another running resource still
  needs keeps running, and the console says so.
- Stopping a resource takes away what it made in the world (its vehicles, peds and objects),
  except what it chose to keep.

### Example: update a resource while the server runs

You changed `resources/[gameplay]/shops/server.lua`. On the console:

```text
romevi › ensure shops
```

The resource stops, reloads from its files and starts. If another running resource depends
on `shops`, the console refuses with `<that resource> depends on shops; stop it first`. Stop
that one first, or restart the whole category with `ensure [gameplay]`.

## exec: more .cfg files

`exec file.cfg` runs another file's lines. It is how `server.cfg` pulls in
`permissions.cfg`, and you can use it to split a long configuration:

```cfg
# server.cfg
exec permissions.cfg
exec resources.cfg
```

```cfg
# resources.cfg
ensure [core]
ensure [gameplay]
```

- At start, `exec` reads the file as part of `server.cfg`. A loop of files including each
  other, a file outside server.cfg's folder, or an unknown command stops the server, naming
  the file and line.
- On the console, `exec file.cfg` runs the file line by line while the server runs, and shows
  each line. `set`, `ensure`, `add_ace` and the rest take effect at once. Lines that are only
  read at start (`endpoint_add_tcp`, `set license_key` and the like) are refused with a note.
- A file must be inside server.cfg's folder, and files may nest at most 8 deep.

## When a resource fails

A broken resource never stops the server. It is reported on the console and left out; the
others start normally. Players are never sent a resource that is not running. The report
says what is wrong, in which file and on which line:

```text
resource  error: chat did not start: manifest.lua line 9: in `files`, `html/index.html` is not a .lua, .json or .txt file; scripts and their data are only those. A page's files (HTML, CSS, JavaScript, images, fonts) go in `files` of a resource with `ui_page`
resource  error: jobs did not start: server.lua line 42: attempt to index a nil value (local 'job')
resource  error: shops did not start: it depends on `money`, which did not load: `server_scripts` names money.lua, which does not exist in resources/[core]/money
```

`resources` on the console lists each resource with the same reason. Send that line to the
resource's author if you did not write it.

## Resources from the portal

On the portal you can upload resources as **assets** and assign them to your server (Assets,
then the asset's page). When the server starts, it downloads each assigned asset, checks it
against its SHA-256, and keeps it in memory only. Start one by its asset name like any
resource:

```cfg
ensure my-asset
```

A new version of an asset loads at the next server start.

## FiveM resources

A FiveM resource does not run as it is. ROME VI reads `manifest.lua`, not `fxmanifest.lua`,
and has no client scripts. A FiveM resource dropped into `resources` is left out with a
message saying why. Ask its author for a ROME VI version, or port it: the developer guide's
[Porting from FiveM](../developers/porting.md) shows how.

## Where resources keep data

Resources save into `db/framework.sqlite` (SQLite). There is no MySQL server to set up:
ROME VI has oxmysql's functions built in, on SQLite.

## Next

- [Permissions](permissions.md): who may run which command.
- [The console](console.md): every console command.
