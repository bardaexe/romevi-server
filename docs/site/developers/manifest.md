---
title: The manifest
description: Every manifest.lua key ROME VI reads, what it ignores, and what it refuses.
audience: developers
order: 3
section: Scripting
---

# The manifest

Each resource folder has a `manifest.lua`. It names the resource's scripts, files and
dependencies, in FiveM's words. ROME VI does not read `fxmanifest.lua`.

```lua
fx_version 'cerulean'                     -- read and ignored
game 'gta6'                               -- read and ignored
description 'Shops for every district'

shared_script 'config.lua'                -- runs before the server scripts
server_scripts { 'server/main.lua', 'server/db.lua' }
files { 'data/items.json' }               -- data the scripts read
dependency 'money'                        -- starts first

ui_page 'ui/index.html'                   -- a page drawn over the game
ui_sites { 'https://cdn.jsdelivr.net' }   -- sites on the web the page may reach
```

Each list key has a singular form for one entry: `server_script 'a.lua'` and
`server_scripts { 'a.lua', 'b.lua' }` mean the same.

## The keys

| Key | What it does |
| --- | --- |
| [`server_scripts`](ref:manifest/server_scripts) / `server_script` | The Lua scripts the server runs, in order |
| [`shared_scripts`](ref:manifest/shared_scripts) / `shared_script` | Scripts that run **before** the server scripts: config, shared tables. Nothing is shared with players |
| [`files`](ref:manifest/files) / `file` | Without `ui_page`: data the scripts read with `LoadResourceFile`, `.lua`, `.json` and `.txt` only. With `ui_page`: the page's files, of any kind |
| [`dependencies`](ref:manifest/dependencies) / `dependency` | Resources that must run first. Each starts exactly once |
| [`ui_page`](ref:manifest/ui_page) | The page drawn over each player's game. See [Pages](pages.md) |
| [`ui_sites`](ref:manifest/ui_sites) | The `https://` sites the page may reach. None by default |
| [`legacy_client_scripts`](ref:manifest/legacy_client_scripts) | `'yes'` lets FiveM client scripts run in players' games while you port. See [Porting](porting.md) |
| [`client_scripts`](ref:manifest/client_scripts) / `client_script` | Refused unless `legacy_client_scripts 'yes'` is set |

## Read and ignored, quietly

`fx_version`, `game`, `games`, `author`, `description`, `version`, `name`, `repository`,
`lua54`, `use_fxv2_oal`, `use_experimental_fxv2_oal`, `rdr3_warning`, `node_version`,
`convar_category`. Keep them if you like; they change nothing.

## Ignored, with a warning

These mean something on FiveM that ROME VI does not do. The resource still starts, and the
console says why the line does nothing:

| Key | Why |
| --- | --- |
| `loadscreen`, `loadscreen_manual_shutdown`, `loadscreen_cursor` | No loading-screen pages; show a page with `ui_page` once the player is in |
| `data_file`, `this_is_a_map`, `replace_level_meta`, `before_level_meta`, `after_level_meta` | ROME VI does not stream game data files or maps |
| `export`, `exports`, `server_export`, `server_exports` | Exports are registered from scripts with `exports('name', fn)` |
| `provide`, `provides` | A resource cannot stand in for another; depend on the real name |
| `escrow_ignore`, `dependency_escrow` | Escrow (encrypted) resources cannot run here |
| `server_only`, `clr_disable_task_scheduler`, `disable_lazy_natives` | No meaning in ROME VI |

Any other unknown key, such as the typo `server_scirpt`, is a warning with its line.

## Paths

- Write every path out in full, relative to the resource's folder: `server/main.lua`.
- No wildcards in script lists (`server/*.lua` is refused). Only a page's `files` may use
  patterns: `*` inside one folder name, `**` across folders (`ui/assets/**/*`).
- No other resource's files (`@ox_lib/init.lua`). Depend on the resource and use its exports.

## Limits

- A resource's scripts and data may not pass 8 MiB.
- A page: 16 MiB a file, 64 MiB and 2048 files in all; 256 MiB for every running page
  together.

## When the manifest is wrong

The resource does not start, and the console names the line:

```text
resource  error: chat did not start: manifest.lua line 9: in `files`, `html/index.html` is not a .lua, .json or .txt file; scripts and their data are only those. A page's files (HTML, CSS, JavaScript, images, fonts) go in `files` of a resource with `ui_page`
```

## From a FiveM manifest

`tools/convert-fivem.py`, shipped with the server, writes a `manifest.lua` from an
`fxmanifest.lua`: wildcards expanded, the page and its files, manifest exports noted, MySQL
includes dropped, and `legacy_client_scripts 'yes'` set when there are client scripts.

```sh
python tools/convert-fivem.py resources/[fivem]/shops --dry-run
python tools/convert-fivem.py resources/[fivem]/shops -o resources/[local]/shops
```

It does not touch the scripts. See [Porting from FiveM](porting.md).
