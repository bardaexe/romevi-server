---
title: The manifest
description: The sixteen keys of manifest.toml, what each takes, their limits, and what happens when one is wrong.
audience: developers
order: 4
section: Scripting
---

# The manifest

A resource is a folder with a `manifest.toml`. The manifest says what the resource is made of: its
scripts, its files, the resources it needs, its page and the game assets it streams. A folder
without one is not a resource.

The manifest is a [TOML](https://toml.io) file, like the server's own `server.toml`. It only lists: nothing in it runs. It
has sixteen keys, and nothing else:

```toml
# manifest.toml
description = "Shops for every district"
author = "Ana"
version = "1.0.0"

scripts = ["config.lua", "server.lua"]
dependencies = ["bank"]

ui_page = "ui/index.html"
files = ["ui/index.html", "ui/app.js", "ui/style.css", "ui/images/*.png"]
ui_sites = ["https://example.com"]
permissions = { sites = "Pictures for the shop" }
```

A one-line manifest is enough for most resources:

```toml
# manifest.toml
scripts = ["server.lua"]
```

## The keys

| Key | Takes | What it does |
| --- | --- | --- |
| [`scripts`](ref:manifest/scripts) | A list of paths | The resource's scripts, run on the server in this order when it starts. [`require`](ref:global/require) finds these and only these. |
| [`files`](ref:manifest/files) | A list of paths | Without `ui_page`: data the scripts read with [`Resource.LoadFile`](ref:function/Resource.LoadFile), `.lua`, `.json`, `.txt` and `.png` only. With `ui_page` or `dui_pages`: the pages' files, of any kind. |
| [`dependencies`](ref:manifest/dependencies) | A list of resource names | Resources that must start first, each exactly once. One that fails keeps this one from starting. |
| [`needs_mods`](ref:manifest/needs_mods) | A list of mod ids | [Server mods](../owners/mods.md) this resource needs. It does not start on a server without them, and it cannot add them. |
| [`ui_page`](ref:manifest/ui_page) | A path | The page drawn over each player's game: a HUD, a menu, a shop. See [Pages](pages.md). |
| [`dui_pages`](ref:manifest/dui_pages) | A list of paths | HTML pages an in-game function may draw into the world, on a sign or a screen. See [Pages in the world](world-pages.md). |
| [`gfx_movies`](ref:manifest/gfx_movies) | A list of `.gfx` or `.swf` paths | Game movies: Scaleform files without script, drawn by the game's own UI player. Checked when the resource starts. |
| [`ui_sites`](ref:manifest/ui_sites) | A list of `https://` sites | The sites on the web the pages may reach. None by default. |
| [`permissions`](ref:manifest/permissions) | A table of names and reasons | What the resource wants of players, each with the reason they read before they join. See [Permissions](#permissions). |
| [`replace`](ref:manifest/replace) | A list of file names | Files of `stream/` that stand in for the game's own assets of the same name, `.dds` textures among them. See [Custom assets](custom-assets.md). |
| [`data_files`](ref:manifest/data_files) | A `[[data_files]]` table for each file, with `file` and `as` | Data files (`.meta`, `.xml`, `.zmt`) and the game file each stands in for. |
| [`maps`](ref:manifest/maps) | A list of `.lua` paths | Map placements: objects the server places in the shared world when the resource starts. |
| [`compatible_mode`](ref:manifest/compatible_mode) | `true` or `false` | Whether Pluto's own keywords are plain names in the resource's scripts. `false` by default. |
| [`description`](ref:manifest/description) | Text | What the resource is, for people: the console's `resources` shows it. |
| [`author`](ref:manifest/author) | Text | Who made it. |
| [`version`](ref:manifest/version) | Text | Its version. |

`description`, `author` and `version` are one line of at most 200 characters.

## How it is written

- A key, `=`, and its value: `version = "1.0.0"`. The order of the keys does not matter.
- Text is in quotes, `"..."` or `'...'`. `true` and `false` have none.
- A list is in square brackets, also when it has one entry: `scripts = ["server.lua"]`. It may go over
  several lines, and a comma after its last entry is fine.
- Each key is written once.
- A comment begins with `#`.
- A line in brackets, such as `[permissions]` or `[[data_files]]`, begins a table, and every key below it
  belongs to that table. Write the tables last, after all other keys.

```toml
# manifest.toml
description = "A garage with its own sign"

scripts = [
    "config.lua", # first: the other script reads it
    "server.lua",
]
replace = ["garage_sign.ztd"]

[permissions]
screenshots = "Staff look at your screen when you are reported"

[[data_files]]
file = "data/handling.meta"
as = "common:/data/handling.meta"

[[data_files]]
file = "data/shelf.zmt"
as = "garage/shelf"
```

The ROME VI extension for Visual Studio Code completes the keys and marks mistakes while you type. Another
editor that reads JSON schemas does the same with this as the file's first line:

```toml
#:schema https://docs.romevi.net/schema/manifest.json
```

## Scripts

- Scripts end in `.lua`. They are written in [Pluto](pluto.md), a superset of Lua.
- The scripts run on the server, one after the other in the order written, when the resource
  starts. Put what the others use first: `scripts = ["config.lua", "server.lua"]`.
- Write every path in full from the resource's folder: `server/main.lua`. Wildcards are not
  supported in `scripts`: list each file.
- No other resource's files (`@bank/lib.lua`). Depend on that resource and use what it exports.
  See [Resources together](resources-together.md).

[Server scripts](server-scripts.md) says how they run.

## Files

Without `ui_page`, `files` lists data the scripts read with `Resource.LoadFile`: `.lua`,
`.json`, `.txt` and `.png` files only, written in full. With `ui_page` or `dui_pages` the
pictures are the page's, and scripts cannot read them: keep pictures for the phone in a resource without a page.

```toml
# manifest.toml
scripts = ["server.lua"]
files = ["data/items.json"]
```

With `ui_page`, `files` lists the page's files, of any kind (HTML, CSS, JavaScript, images,
fonts), and entries may be patterns: `*` inside one folder name, `**` across folders
(`ui/assets/**/*`). Every file `files` lists is then part of the page and is sent to players'
games. The scripts and the manifest are never sent, whatever a pattern matches. The page itself
need not be listed again. Do not list the manifest.

A resource with a page that also has data its players should not read keeps that data in a
script: a `config.lua` in `scripts` that returns a table, read with `require`.

## Dependencies

```toml
# manifest.toml
dependencies = ["bank", "chat"]
scripts = ["server.lua"]
```

Each dependency starts before this resource, exactly once, however many resources name it. If
one fails to start, this one does not start either. Dependencies that go round in a cycle are
refused, and the error names the cycle (`a → b → a`). A chain of dependencies may be as long as
you like, and a server runs any number of resources. Name every resource whose exports you
import
([`Resource.Import`](ref:function/Resource.Import)) here.

## Page and sites

`ui_page` names one HTML file of the resource. It cannot be a web address: ship the page's
files with the resource. A resource has one page; its background is transparent, so the game
shows through.

`ui_sites` lists the sites on the web the page may reach. Each entry is `https://` and a host
name, with a port if it is not 443; `https://*.example.com` is example.com and every name under
it. No path, no `http://`, no address in digits, nothing on the player's own network. A request
anywhere else fails as if the site were down. A page reaches at most 32 sites. Each
player decides about every site before they join (see [Permissions](#permissions)).

`dui_pages` names the HTML files of the resource an in-game function may draw into the world
with `Dui.Create`, up to 32; like `ui_page`, they cannot be web addresses and need not be listed
in `files` again. See [Pages in the world](world-pages.md).

## Permissions

Some things a player decides for themselves. Your resource names them in `permissions`, each with
the reason the player reads:

```toml
# manifest.toml
ui_sites = ["https://example.com"]

[permissions]
screenshots = "Staff look at your screen when you are reported"
email = "We send your receipts there"
late_files = "New cars arrive while you play"
sites = "Pictures for the shop"
```

| Name | What the player allows |
| --- | --- |
| `screenshots` | Pictures of their game, of their own view or from a place, for [`player:TakePhoto`](captures.md) |
| `microphone` | Recordings of their voice, for [`player:RecordVoice`](recordings.md) |
| `screen` | Recordings of their game, for [`player:RecordScreen`](recordings.md#recording-the-game) |
| `email`, `about` | These fields of their ROME VI profile, for [`player:GetProfile`](player-profiles.md) |
| `late_files` | Files your server adds while they play are downloaded at once; otherwise they wait for their next join |
| `sites` | Nothing by itself: it gives the reason for the sites of `ui_sites`, and may be left out |

- **The player is asked once, before they join**, by their launcher, in one window with everything
  your server's resources want. Each thing can be allowed or not on its own, and nobody is kept out for
  a no. All but `email` starts on *Allow*, and counts only once they press the button to join. Nothing is
  ever asked while they play.
- A reason is required for every name you list: one line of 1 to 120 characters. It is shown as your
  server's own words. A missing or longer one, or a name that is not in the table, keeps the resource
  from starting, and the console says which.
- **A resource gets only what its own manifest names.** Asking for something it does not name is an
  error in the script.
- A resource that starts, or names something new, while players are on gets it from each of them only
  after their next join. Until then it is refused.
- Answers are kept on the player's PC, and they can take one back at any time in their launcher; it
  counts within two seconds. Your game mode must work for a player who allows nothing.
- All resources together may want 64 things. What is past that is never asked about or allowed, and
  the console says so.

`gfx_movies` names the resource's game movies: Scaleform files (`.gfx` or `.swf`) for the game's
own UI player, which draws them crisply in the game's style and costs far less than a page. A
movie holds shapes, text fields, fonts and frames, and **no script**. When the resource starts,
the server reads every movie and refuses the resource, naming the tag and where it is, if a movie:

- holds ActionScript (`DoAction`, `DoInitAction`, `DoABC`), a button with actions, or a
  placement with clip actions;
- holds binary data, or images, gradients or sounds kept as outside files;
- imports from any name but the game's font library (`gfxfontlib.swf`) and icon movie
  (`gamepad_icons.gfx`);
- is compressed (its first three bytes must be `GFX` or `FWS`; a compressed file starts with `C`
  or `Z`), or does not declare
  ActionScript 3 (its first tag, after an exporter's own `ExporterInfo`, is `FileAttributes` with
  the ActionScript 3 flag);
- is over 1 MiB, or the resource's movies are over 2 MiB together.

A resource lists up to 8 movies; they need not be listed in `files` again. Players download them
with the pages' files, and an in-game function shows them with `Gfx.Create`. See
[Game movies](game-movies.md).

## Compatible mode

```toml
# manifest.toml
compatible_mode = true
scripts = ["server.lua"]
```

Pluto has seven keywords that Lua does not: `switch`, `continue`, `enum`, `new`, `class`, `parent`
and `export`. With `compatible_mode = true` they are plain names in every script and in-game function
of the resource, for scripts written as plain Lua. Without the key, or with `false`, they are
keywords. See [Keywords and compatible mode](pluto.md#keywords-and-compatible-mode).

## Paths and names

- Paths are relative to the resource's folder and stay inside it: letters, digits, `.`, `_`,
  `-` and `/`, up to 192 characters, no `.` or `..` folder.
- A resource's name is its folder's name: lower-case letters, digits, `_` and `-`, up to 64
  characters. Dependencies are named the same way.

## Limits

- A script or data file: at most 1024 KiB.
- `scripts` and `files` together list at most 63 entries (the manifest is the 64th file).
- A page: 16 MiB a file, 64 MiB and 2048 files in all. Every running resource's pages together:
  256 MiB.
- Game movies: 8 a resource, 1 MiB each and 2 MiB together.

## When the manifest is wrong

The resource does not start, and the console names the line and what is wrong. Every key that
is not one of those above stops the resource:

```text
manifest.toml:2: unknown key 'game'
```

A key that is close to a real one is named:

```text
manifest.toml:4: unknown key 'scirpts' (did you mean 'scripts'?)
```

Other mistakes read the same way:

```text
manifest.toml:5: `scripts` takes a list, scripts = ["server.lua"], not text
manifest.toml:5: in `scripts`, `server/*.lua` uses wildcards; list each file by its name (`lib/util.lua`). Only the `files` of a resource with `ui_page` may be patterns
```

A folder without a manifest is refused:

```text
resources/[local]/shops has no manifest.toml; every resource needs one, listing its scripts (scripts = ["server.lua"])
```

A manifest called `manifest.pluto` is not read either, and a script that ends in `.pluto` is refused: rename
the script to `.lua`, and its name in the manifest too.

```text
resources/[local]/shops has a manifest.pluto, which is not read: write it as manifest.toml (scripts = ["server.lua"])
```

The same goes for a `manifest.lua`, the manifest of older versions: it is not read any more, and the resource does
not start until it has a `manifest.toml`. See [The manifest is TOML](migrating.md#the-manifest-is-toml).
