---
title: Resources
description: What a resource is, its manifest, category folders, starting and stopping, dependencies, and what players download.
audience: owners
order: 4
section: Configuration
---

# Resources

A **resource** is a folder of scripts, and sometimes a web page, that adds something to
your server: a chat, spawn points, a job, a game mode. The server itself does almost nothing
without them: a resource even puts players into the world
([The resource that spawns players](#the-resource-that-spawns-players)). This page shows what a resource is, where it goes, and how to start and stop it.

## What a resource is

Resources live in the `resources` folder beside `server.toml`. Each resource is a folder with a
`manifest.toml` in it:

```text
resources/
  chat/
    manifest.toml
    server.lua
    ui/index.html
  spawn/
    manifest.toml
    server.lua
```

- A resource is named after its folder: the folder `chat` is the resource `chat`.
- Its scripts run on the server, and only there.
- It may have a page: HTML, CSS and JavaScript drawn over each player's game, such as a HUD,
  a menu or a chat box.

## The manifest

Every resource has a `manifest.toml`. It says what the resource is made of:

```toml
# manifest.toml
description = "Spawn points for free roam"
author = "Ana"
version = "1.0.0"

scripts = ["server.lua"]
dependencies = ["chat"]
```

A folder without one is not started, and the console says so:

```text
resources/shops has no manifest.toml; every resource needs one, listing its scripts (scripts = ["server.lua"])
```

A resource with only a `manifest.lua` was written for an older version, and does not start
([what to do](troubleshooting.md#it-still-has-a-manifestlua)).

The manifest takes sixteen keys, and no others:

| Key | What it says |
| --- | --- |
| [`scripts`](ref:manifest/scripts) | The resource's scripts, run on the server in this order when it starts |
| [`files`](ref:manifest/files) | Its other files: data its scripts read, and its page's files |
| [`dependencies`](ref:manifest/dependencies) | Resources that must start before it |
| [`ui_page`](ref:manifest/ui_page) | Its page, drawn over each player's game |
| [`ui_sites`](ref:manifest/ui_sites) | The sites on the web its page may reach; none by default |
| [`permissions`](ref:manifest/permissions) | What it wants of players, with the reasons they read before they join |
| [`replace`](ref:manifest/replace) | Files of its `stream/` folder that stand in for the game's own |
| [`data_files`](ref:manifest/data_files) | Data files that stand in for the game's own |
| [`maps`](ref:manifest/maps) | Its map placements |
| [`dui_pages`](ref:manifest/dui_pages) | Pages its in-game functions may draw into the world |
| [`compatible_mode`](ref:manifest/compatible_mode) | Whether its scripts are written as plain Lua, with Pluto's own keywords free as names |
| [`description`](ref:manifest/description) | What it is; `resources` on the console shows it |
| [`author`](ref:manifest/author) | Who made it |
| [`version`](ref:manifest/version) | Its version |

Any other key stops the resource from starting, and the message names the key and its line.
Writing manifests is the resource author's job; the developer guide's
[The manifest](../developers/manifest.md) has every detail.

## Category folders

You can group resources in **category folders**. A folder whose name is in square brackets is
not a resource; it holds resources. Categories can hold categories.

```text
resources/
  [core]/
    spawn/          ensure spawnmanager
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
list them.

## The resource that spawns players

The server itself puts nobody into the world. A new server therefore starts with one small resource,
`resources/spawnmanager`, which `romevi-server init` writes and every [set-up template](templates.md) uses. It
gives a player who joins a look and a place, and the camera comes down from the sky onto them. After a
death the server brings them back by itself
([Death and respawn](server-toml.md#death-and-respawn)).

Both settings are lists at the top of `resources/spawnmanager/server.lua`:

| Setting | What it says |
| --- | --- |
| `SPAWN_POINTS` | Where players stand, one after the other: x, y, z and the way they face, in degrees. Give the height of the ground: a player put higher falls |
| `LOOKS` | Who they are while they have no skin of their own: [ped models](/catalog/peds). Empty (`{}`), they are the game's own character |

After a change, type `ensure spawnmanager` on the console. A look is kept for the player's account like any
skin, so new `LOOKS` are for players who have none yet; [`skin_clear`](ref:command/skin_clear) takes
kept skins away.

**With another resource that spawns players, nobody is spawned twice.** One second after a player
joined, `spawnmanager` looks whether another resource ordered a spawn for them, and then leaves them to it.
While another resource holds their spawn, as a character screen does, it waits. When that resource
lets go without having spawned them, `spawnmanager` does. So a resource that needs longer than a second
before it spawns a player holds their spawn meanwhile
([`player:SetSpawnHold`](ref:method/Player:SetSpawnHold)). If yours does neither, take `"spawnmanager"` out of
`start`, and yours alone decides.

**An older server without it:** run `romevi-server init` in the server's folder. It writes
`resources/spawnmanager` and leaves your files as they are. Then add `"spawnmanager"` to `start` under `[resources]`.

## Starting resources at boot

List them in `server.toml`. They start in that order, each after the resources it depends on:

```toml
[resources]
start = [
    "[core]",
    "chat",
    "nui-demo",
]
```

`server.toml` is the only start list: with an empty list the server starts without resources. There is
no limit on how many resources a server runs: a full game mode with a few hundred resources
starts like a small one.

## The resource commands

These work on the console while the server runs. Each takes a resource or a `[category]`.

| Command | What it does |
| --- | --- |
| [`ensure name`](ref:command/ensure) | Start it; if it already runs, restart it from its files |
| [`start name`](ref:command/start) | Start it. Refused if it already runs |
| [`stop name`](ref:command/stop) | Stop it. Refused while another running resource depends on it |
| [`restart name`](ref:command/restart) | Stop it, then start it again from its files |
| [`refresh`](ref:command/refresh) | Restart every running resource from its files |
| [`resources`](ref:command/resources) | List every resource: running, stopped, or why it failed |
| [`exec file.toml`](ref:command/exec) | Read a file of the server's folder again and start the resources of its list that do not run |

A few things to know:

- New folders are found without a restart: `ensure newthing` works as soon as the folder
  is there. **Tab** on the console completes resource and category names.
- `stop [gameplay]` stops dependants first. A resource that another running resource still
  needs keeps running, and the console says so.
- Stopping a resource takes away what it made in the world (its vehicles, peds and objects),
  except what it chose to keep with
  [`entity:SetLifetime`](ref:method/Entity:SetLifetime).
- Players stay on the server while resources stop and start.

### Example: update a resource while the server runs

You changed `resources/[gameplay]/shops/server.lua`. On the console:

```text
romevi › ensure shops
```

The resource stops, reloads from its files and starts. If another running resource depends
on `shops`, the console refuses with `<that resource> depends on shops; stop it first`. Stop
that one first, or restart the whole category with `ensure [gameplay]`.

## Dependencies

A resource lists the resources it needs with `dependencies` in its manifest.

- At boot, a resource's dependencies start before it, even ones `server.toml` does not list.
- If a dependency does not load or start, the resource that needs it does not start either,
  and the console says which one failed and why.
- On the console, `start` refuses a resource whose dependency is not running:
  ``<name> depends on `<missing>`, which is not running; start it first``. Start the dependency
  first.
- Two resources that depend on each other, directly or through others, are refused with
  `its dependencies go round in a cycle (...)`.

## What players download

Players' games download a resource's **page** (the `ui_page` and the files it lists for the
page: HTML, CSS, JavaScript, images, fonts) and its **streamed assets** (the files of its
`stream/` folder and its `data_files`: models, textures and the game's other formats).

- A resource's scripts and its manifest stay on the server. They are never sent to a
  player.
- A resource can also run a short **in-game function** in a player's game. Only that
  function's text is sent, when the server runs it.
- A page's file can be at most 16 MiB, and a page at most 64 MiB and 2048 files. All pages
  together can be at most 256 MiB.
- Players are never sent a resource that is not running.
- A page downloads after everything else the game and the server send each other, so a large
  page never holds up the players' movement or the server's messages. Players see a page once
  all of its files are in.

### Streamed assets

- Each player's game downloads a file once, by its hash, and keeps it for every server that
  streams the same file. Most players get them in the launcher before the game starts, with a
  progress bar; a game that joins without them downloads them itself.
- The server checks every file when its resource starts: only the game's own formats, each with
  its header, no code of any kind. A file that fails stops its resource, and the console says
  which and why. Players' games check every file again, and its hash, before the game sees it.
- What you allow is in `server.toml`, under `[assets]`:

| Setting | Default | What it does |
| --- | --- | --- |
| [`enabled`](ref:setting/assets) | `true` | Whether resources may stream assets at all. |
| [`replace`](ref:setting/assets_replace) | `true` | Whether a resource may replace the game's own assets, its textures among them (`replace`, `Textures.Replace`). |
| [`max_file_mb`](ref:setting/assets_max_file_mb) | `256` | The largest file, in MiB (at most 2048). |
| [`max_resource_mb`](ref:setting/assets_max_resource_mb) | `2048` | The most one resource streams, in MiB. |
| [`max_total_mb`](ref:setting/assets_max_total_mb) | `8192` | The most every running resource streams together, in MiB. |
| [`max_files`](ref:setting/assets_max_files) | `4096` | The most files every running resource streams together. |
| [`download_kib_player`](ref:setting/assets_download_kib_player) | `0` | Each player's download rate in KiB a second; 0 for no limit. |
| [`download_kib_total`](ref:setting/assets_download_kib_total) | `0` | Every player's downloads together, in KiB a second; 0 for no limit. |

```toml
[assets]
max_total_mb = 4096
download_kib_player = 8192
```

- A resource whose files would go over a limit does not start, and the console says which
  limit. A resource that streams the same game name as a running one, with other content, does
  not start either: rename one file.
- Resources from the portal (below, for developers) cannot stream assets: they are kept in memory only.
- The server keeps the files' hashes in `db/asset-hashes.json`, so a restart does not read every
  file again. Deleting it costs one read of each file at the next start.

## A list in a file of its own

A long list can live in its own file. `include`, above the first `[table]` line of `server.toml`,
reads other `.toml` files of the server's folder first:

```toml
include = ["permissions.toml", "resources.toml"]
```

```toml
# resources.toml
[resources]
start = ["[core]", "[gameplay]"]
```

The lists of all files add up, in the order the files are read: those a file includes, then its own.
[More than one file](server-toml.md#more-than-one-file) has the rules.

On the console, `exec resources.toml` reads the file while the server runs and starts what does not
run yet. Resources that run are left alone.

## When a resource fails

A broken resource never stops the server. It is reported on the console and left out; the
others start normally. The report says what is wrong, in which file and on which line:

```text
resource  error: chat did not start: manifest.toml:9: in `files`, `html/index.html` is not a .lua, .json, .txt or .png file; scripts and their data are only those. A page's files (HTML, CSS, JavaScript, images, fonts) go in `files` of a resource with `ui_page`
resource  error: jobs did not start: server.lua line 42: attempt to index a nil value (local 'job')
resource  error: shops did not start: it depends on `money`, which did not load: `scripts` names money.lua, which does not exist in resources/[core]/money
```

`resources` on the console lists each resource with the same reason. Send that line to the
resource's author if you did not write it. [Troubleshooting](troubleshooting.md#a-resource-does-not-start)
lists the common ones.

## Resources from the portal

Hosted assets are for ROME VI developers for now: only an account with the developer role sees
them on the portal, and a server loads only the assets of a developer's account. Everyone else
runs their resources from the `resources` folder, as above.

On the portal a developer can upload resources as **assets** and assign them to their server
(Assets, then the asset's page). When the server starts, it downloads each assigned asset, checks it
against its SHA-256, and keeps it in memory only. An asset is a resource like any other, with
its own manifest. Start one by its asset name:

```toml
[resources]
start = ["my-asset"]
```

A new version of an asset loads at the next server start.

## Where resources keep data

Resources save into `db/framework.sqlite` (SQLite), with small values kept by name or with SQL.
There is no database server to set up. Back it up with the rest of the `db` folder; see
[Install](install.md#back-up).

Resources can also keep their own files, such as maps and saved layouts, in `db/files/`, one
folder per resource (`db/files/race/`). They are apart from the resource's own folder, so
updating or replacing a resource keeps them; deleting a resource's folder there deletes its
files. A resource reaches only its own folder, with plain names, and these limits hold:

| Setting | Default | What it does |
| --- | --- | --- |
| [`files_max_file_mb`](ref:setting/files_max_file_mb) | `4` | The largest file, in MiB (at most 8). |
| [`files_max_resource_mb`](ref:setting/files_max_resource_mb) | `256` | The most one resource keeps, every file together, in MiB. |
| [`files_max_count`](ref:setting/files_max_count) | `1000` | The most files one resource keeps (at most 10000). |

```toml
[files]
max_resource_mb = 1024
```

A write past a limit fails in the resource's script, which is told which limit; the files
already kept stay as they were.

## Recordings of players

A resource may record a player's microphone or game ([Recordings of
players](../developers/recordings.md)), if that player allowed it in their launcher before they joined. The
recordings are kept in `db/recordings/`, one folder per resource, apart from its files. Voice
takes about 14 MB an hour; the game's picture and sound about 400 MB an hour at 800 kbit/s and 720 MB at 1500.
These limits hold:

| Setting | Default | What it does |
| --- | --- | --- |
| [`recordings_max_resource_mb`](ref:setting/recordings_max_resource_mb) | `1024` | The most one resource keeps, every recording together, in MiB; `0` turns recordings off. |
| [`recordings_max_total_mb`](ref:setting/recordings_max_total_mb) | `8192` | The most every resource keeps together, in MiB. |
| [`recordings_max_at_once`](ref:setting/recordings_max_at_once) | `32` | The most recordings under way on the whole server. |
| [`recordings_max_minutes`](ref:setting/recordings_max_minutes) | `10` | The longest one recording runs, in minutes (at most 60). |
| [`recordings_max_screen_kbps`](ref:setting/recordings_max_screen_kbps) | `1500` | The most kbit/s a screen recording is encoded at, 200 to 4000; a script that asks for more gets this. A recording made on a PC without an H.264 encoder keeps to it with a smaller picture, a lower quality and fewer frames. |

```toml
[recordings]
max_resource_mb = 0
```

A recording that would pass a limit ends and keeps what it had, and a new one is refused. A
recording cut off (the server stopped, the player left) is still a file that plays: the server
keeps it as it was at its next start. Nothing deletes a recording by itself. Recordings are players' voices: delete those your server no
longer needs, and say on your server's page what you record and why.

## Next

- [Permissions](permissions.md): who may run which command.
- [The console](console.md): every console command.
