---
title: The manifest
description: The thirteen keys of manifest.lua, what each takes, their limits, and what happens when one is wrong.
audience: developers
order: 4
section: Scripting
---

# The manifest

A resource is a folder with a `manifest.lua`. The manifest says what the resource is made of:
its scripts, its files, the resources it needs, its page and the game assets it streams. Only that name is a manifest: a
folder without `manifest.lua` is not a resource.

The manifest is Lua, and it only lists. It has thirteen keys, and nothing else:

```lua
description 'Shops for every district'
author 'Ana'
version '1.0.0'

scripts { 'config.lua', 'server.lua' }
dependency 'bank'

ui_page 'ui/index.html'
files { 'ui/index.html', 'ui/app.js', 'ui/style.css', 'ui/images/*.png' }
ui_sites { 'https://example.com' }
```

A one-line manifest is enough for most resources:

```lua
script 'server.lua'
```

## The keys

| Key | Takes | What it does |
| --- | --- | --- |
| [`scripts`](ref:manifest/scripts) / `script` | A list of paths | The resource's Lua scripts, run on the server in this order when it starts. [`require`](ref:global/require) finds these and only these. |
| [`files`](ref:manifest/files) / `file` | A list of paths | Without `ui_page`: data the scripts read with [`Resource.LoadFile`](ref:function/Resource.LoadFile), `.lua`, `.json` and `.txt` only. With `ui_page` or `dui_pages`: the pages' files, of any kind. |
| [`dependencies`](ref:manifest/dependencies) / `dependency` | A list of resource names | Resources that must start first, each exactly once. One that fails keeps this one from starting. |
| [`ui_page`](ref:manifest/ui_page) | A path | The page drawn over each player's game: a HUD, a menu, a shop. See [Pages](pages.md). |
| [`dui_pages`](ref:manifest/dui_pages) / `dui_page` | A list of paths | HTML pages an in-game function may draw into the world, on a sign or a screen. See [Pages in the world](world-pages.md). |
| [`gfx_movies`](ref:manifest/gfx_movies) / `gfx_movie` | A list of `.gfx` or `.swf` paths | Game movies: Scaleform files without script, drawn by the game's own UI player. Checked when the resource starts. |
| [`ui_sites`](ref:manifest/ui_sites) / `ui_site` | A list of `https://` sites | The sites on the web the pages may reach. None by default. |
| [`replace`](ref:manifest/replace) | A list of file names | Files of `stream/` that stand in for the game's own assets of the same name, `.dds` textures among them. See [Custom assets](custom-assets.md). |
| [`data_files`](ref:manifest/data_files) / `data_file` | A list of `{ file = ..., as = ... }` | Data files (`.meta`, `.xml`, `.zmt`) and the game file each stands in for. |
| [`maps`](ref:manifest/maps) / `map` | A list of `.lua` paths | Map placements: objects the server places in the shared world when the resource starts. |
| [`description`](ref:manifest/description) | Text | What the resource is, for people: the console's `resources` shows it. |
| [`author`](ref:manifest/author) | Text | Who made it. |
| [`version`](ref:manifest/version) | Text | Its version. |

Each list key has a singular spelling for one entry: `script 'server.lua'` and
`scripts { 'server.lua' }` mean the same. A list key may be written more than once; the lists
add up. `description`, `author` and `version` are one line of at most 200 characters.

## Scripts

- The scripts run on the server, one after the other in the order written, when the resource
  starts. Put what the others use first: `scripts { 'config.lua', 'server.lua' }`.
- Write every path in full from the resource's folder: `server/main.lua`. Wildcards are not
  supported in `scripts`: list each file.
- No other resource's files (`@bank/lib.lua`). Depend on that resource and use what it exports.
  See [Resources together](resources-together.md).

[Server scripts](server-scripts.md) says how they run.

## Files

Without `ui_page`, `files` lists data the scripts read with `Resource.LoadFile`: `.lua`,
`.json` and `.txt` files only, written in full.

```lua
script 'server.lua'
files { 'data/items.json' }
```

With `ui_page`, `files` lists the page's files, of any kind (HTML, CSS, JavaScript, images,
fonts), and entries may be patterns: `*` inside one folder name, `**` across folders
(`ui/assets/**/*`). Every file `files` lists is then part of the page and is sent to players'
games. The scripts and the manifest are never sent, whatever a pattern matches. The page itself
need not be listed again. Do not list `manifest.lua`.

A resource with a page that also has data its players should not read keeps that data in a
script: a `config.lua` in `scripts` that returns a table, read with `require`.

## Dependencies

```lua
dependencies { 'bank', 'chat' }
script 'server.lua'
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
anywhere else fails as if the site were down. A page reaches at most 32 sites. Without
`ui_page` or `dui_pages`, `ui_sites` does nothing and the console says so.

`dui_pages` names the HTML files of the resource an in-game function may draw into the world
with `Dui.Create`, up to 32; like `ui_page`, they cannot be web addresses and need not be listed
in `files` again. See [Pages in the world](world-pages.md).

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
  ActionScript 3 (its first tag is `FileAttributes` with the ActionScript 3 flag);
- is over 1 MiB, or the resource's movies are over 2 MiB together.

A resource lists up to 8 movies; they need not be listed in `files` again. Showing them in the
game, from an in-game function, comes with a later version: for now they are checked only.

## Paths and names

- Paths are relative to the resource's folder and stay inside it: letters, digits, `.`, `_`,
  `-` and `/`, up to 192 characters, no `.` or `..` folder.
- A resource's name is its folder's name: lower-case letters, digits, `_` and `-`, up to 64
  characters. Dependencies are named the same way.

## Limits

- A script or data file: at most 1024 KiB.
- `scripts` and `files` together list at most 63 entries (the manifest is the 64th file), and
  one call lists at most 64.
- A page: 16 MiB a file, 64 MiB and 2048 files in all. Every running resource's pages together:
  256 MiB.
- Game movies: 8 a resource, 1 MiB each and 2 MiB together.

## When the manifest is wrong

The resource does not start, and the console names the line and what is wrong. Every key that
is not one of those above stops the resource:

```text
manifest.lua:2: unknown key 'game'
```

A key that is close to a real one is named:

```text
manifest.lua:4: unknown key 'scirpts' (did you mean 'scripts'?)
```

Other mistakes read the same way:

```text
manifest.lua:5: in `scripts`, `server/*.lua` uses wildcards; list each file by its name (`lib/util.lua`). Only the `files` of a resource with `ui_page` may be patterns
```

A folder without `manifest.lua` is refused:

```text
resources/[local]/shops has no manifest.lua; every resource needs one, listing its scripts (scripts { 'server.lua' })
```
