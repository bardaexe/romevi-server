---
title: Custom assets
description: Streaming your own textures, props, models and data files to players' games, kind by kind, what each player's game does with them, map placements, the game's own map parts and scenery, and the Assets class.
audience: developers
order: 15
section: In players' games
---

# Custom assets

A resource can stream files of the game's own formats to every player's game: its own props
and their textures, models, archetypes and data files. The files live in the resource's
folder; the server checks them when the resource starts, and every player's game downloads them
once, checks them again and gives them to the game.

```text
resources/
  garage-props/
    manifest.pluto
    server.pluto
    stream/
      garage_shelf.zdr      a model
      garage_shelf.ztyp     its archetypes: what the game knows the model by
      garage_shelf.ztd      its textures
```

```lua
-- manifest.pluto
scripts { 'server.pluto' }
```

```lua
-- server.pluto
Assets.OnReady(function(player)
    print(player.Name, 'has the streamed assets')
end)

Object.Create('garage_shelf', Vector3(-995.0, -2705.0, 20.0))
```

That is all: no manifest line lists the `stream/` folder. A streamed model is spawned by its
name like one of the game's own.

## The stream folder

Every file under `stream/` (folders inside it too) is streamed. Each must be one of the game's
formats, made with the game's own tools or a tool that writes them:

| Extension | Kind | What it is | In the game today |
| --- | --- | --- | --- |
| `.ztd` | `texture` | A texture dictionary | Given to the game: new names are added, and a name in `replace` stands in for the game's own. |
| `.zdr` | `model` | A model (drawable) | Given to the game. |
| `.ztyp` | `archetypes` | The archetypes of models: names, sizes, which textures | Given to the game and loaded, so its models can be spawned. |
| `.zdd` | `model` | A model dictionary | Checked and downloaded; given to the game once it is proven in game. |
| `.zft` | `model` | A fragment model (breakable, vehicles) | Checked and downloaded; given to the game once it is proven in game. |
| `.zbn` | `bounds` | Collisions | Checked and downloaded; given to the game once it is proven in game. |
| `.zmap` | `map` | A map section | Checked and downloaded; given to the game once it is proven in game. |
| `.zcd` | `animation` | An animation dictionary | Checked and downloaded; given to the game once it is proven in game. |
| `.zmt` | `metadata` | Compiled metadata | Checked and downloaded; given to the game once it is proven in game. |
| `.zkit` | `kit` | Vehicle kit data | Checked and downloaded; given to the game once it is proven in game. |

"Checked and downloaded" means your server and its players' games handle the file fully today,
and each player's game keeps it; the step that hands it to the game waits for a check in the
game on this build, so nothing is given to the game that could break it. Write resources for
them now: they start working with a client update, without a change to your resource.

Rules for the files:

- Names: letters, digits, `_` and `-`, one extension, at most 80 characters; folders inside
  `stream/` the same, at most 8 deep. A name is the game's name for the asset: `garage_shelf.zdr`
  is the model `garage_shelf`. Case does not matter.
- No code of any kind: a file whose extension is not one of the table's stops the resource
  (`.pluto`, `.lua`, `.dll`, `.exe`, scripts, archives of any sort).
- Each file must start with the game's resource header and be exactly as long as the header
  says. A file a tool cut short, or another kind of file renamed, stops the resource.
- Two files of one name and kind (in two folders) stop the resource; across resources, two
  running resources may stream the same file only when its content is the same.
- Files starting with `.` are skipped. Links are refused.

## Replacing the game's own assets

A streamed file with the name of one of the game's own adds nothing until you list it in
`replace`:

```lua
replace { 'prop_bench_01a.ztd' }
```

Then it stands in for the game's own in every player's game. An asset the game already has
loaded when the file arrives is replaced after the player's next restart of the game; their
state is then `restart` (see below). A server can forbid replacing with
`set assets_replace off`.

## Data files

Data files stand in for one of the game's own data files, named by the game's name for it:

```lua
data_file { file = 'data/handling.meta', as = 'common:/data/handling.meta' }

data_files {
    { file = 'data/carcols.meta', as = 'common:/data/carcols.meta' },
    { file = 'data/shelf.zmt', as = 'garage/shelf' },
}
```

- `file` is a path in the resource, not under `stream/`: `.meta`, `.xml` or `.zmt`.
- `.meta` and `.xml` must be well-formed XML, at most 4 MiB; `.zmt` must have the game's header.
- `as` is the game's name for the file it stands in for (letters, digits, `_`, `-`, `.`, `/`,
  and an optional `name:/` at the start), at most 128 characters. Two entries of one resource
  may not stand in for the same file.
- At most 64 entries.

Data files are checked, listed and downloaded today; they reach the game once their route is
proven in game on this build.

### Changing a few values of a game metadata file

No public tool writes the game's metadata files (`.zmt`: a vehicle's handling, a weapon's info).
`romevi-server asset patch` changes scalar values in a copy of one, its structure untouched:

```text
romevi-server asset patch handlinginfo.zmt --out data/handling_fast.zmt --set 0x1A4:f32=1.25 --set 0x1B0:u32=4
0x1a4: 0000803f -> 0000a03f
0x1b0: 03000000 -> 04000000
Wrote data/handling_fast.zmt
```

- The source is a file you extracted from your own copy of the game; it is never changed, and
  the output must be a new file.
- Each `--set` is `<offset>:<type>=<value>`: the offset in bytes (decimal or `0x` hex), a type of
  `u8`, `u16`, `u32`, `i32`, `u64` or `f32`, and the value. Find an offset by comparing two of
  the game's own files of the same kind (two vehicles' `handlinginfo.zmt`) where they differ.
- The 16-byte header is never changed, and an offset past the end is refused. At most 256 edits.

## Limits

| Limit | Default | Set with |
| --- | --- | --- |
| A file | 256 MiB (2 GiB at most) | [`assets_max_file_mb`](ref:setting/assets_max_file_mb) |
| A resource | 2048 MiB | [`assets_max_resource_mb`](ref:setting/assets_max_resource_mb) |
| Every running resource together | 8192 MiB | [`assets_max_total_mb`](ref:setting/assets_max_total_mb) |
| Files of every running resource | 4096 | [`assets_max_files`](ref:setting/assets_max_files) |
| `replace` entries | 1024 | |

A resource that breaks one does not start, and the console names the file and the rule:

```text
resource  error: garage-props did not start: stream/garage_shelf.zdr is refused: its header says 4112 bytes, the file has 4111
resource  error: garage-props did not start: stream/run.lua: `run.lua` is not an asset file this place takes (code, scripts and unknown kinds never are)
```

## Checking a resource without a server

`romevi-server asset check <resource folder>` runs the server's rules (with their default
limits) on one resource and prints each streamed file's kind, size and name, then the totals; or
why the resource would not start. Nothing is started and nothing is written.

```text
romevi-server asset check resources/garage-props
model          0.1 MiB  stream/garage_shelf.zdr
archetypes     0.0 MiB  stream/garage_shelf.ztyp
texture        0.5 MiB  stream/garage_shelf.ztd
3 files, 0.6 MiB
```

`romevi-server asset survey <folder>` counts, for a folder of files you extracted from your own
game, the header versions and sizes of each kind: what the server's header checks compare with.

## What players' games do

1. When a player joins with the launcher, the launcher downloads what they do not have yet,
   with a progress bar, before the game starts. A game that joins without them downloads them
   itself, after everything else the server sends.
2. Every file is kept by its hash on the player's disk, shared by every server: a file several
   servers stream is downloaded once.
3. Each file's hash is checked when it arrives and again before the game gets it. A file that
   does not match is deleted and fetched again; three in a row stop the download and the game
   reports `hash`.
4. The game gets each file as soon as it is in. A model, its archetypes and its textures are
   usable together once all three arrived.

Players can say no to streamed assets, or ask before downloads over a size, in the launcher's
settings. A player whose game took none reports `declined`; your resource decides what that
means, for example by keeping them out of a place that needs the assets.

The game does not spawn an entity whose model it does not have yet: other players see it, and
the player sees it as soon as their game has the files.

## Map placements

A map file places props the server keeps in the world: list it under
[`maps`](ref:manifest/maps), and it returns its placements. Nothing else runs in it.

```lua
-- manifest.pluto
scripts { 'server.pluto' }
maps { 'maps/garage.pluto' }
```

```lua
-- maps/garage.pluto
return {
    { model = 'garage_shelf', position = { x = -1000.0, y = -2705.0, z = 20.0 }, heading = 90.0 },
    { model = 'garage_shelf', position = { -1000.0, -2708.0, 20.0 }, frozen = false },
}
```

| Key | Takes | Default |
| --- | --- | --- |
| `model` | A model's name or 64-bit key: the game's own or one a resource streams. | Required. |
| `position` | A `Vector3`, `{ x = .., y = .., z = .. }` or `{ x, y, z }`, on the map. | Required. |
| `heading` | Degrees. | `0` |
| `frozen` | `true`: nobody's game simulates it and it stays exactly there. `false`: it falls and can be pushed. | `true` |

The maps load before the resource's scripts run. Each placement is an [`Object`](ref:class/Object)
of the resource: it counts toward the resource's entity limit (`resource_entity_limit`), players
see it by distance like any shared object, and it goes when the resource stops. A map file has at
most 1024 placements; a placement that is not valid stops the resource from starting and says
which one.

| Function | What it does |
| --- | --- |
| [`Map.Load(name)`](ref:function/Map.Load) | Places a map again after `Map.Unload`; the number of objects. |
| [`Map.Unload(name)`](ref:function/Map.Unload) | Removes a map's objects. |
| [`Map.IsLoaded(name)`](ref:function/Map.IsLoaded) | Whether they are in the world. |
| [`Map.List()`](ref:function/Map.List) | The manifest's map files. |
| [`Map.GetObjects(name)`](ref:function/Map.GetObjects) | The map's objects still there. |

`name` is the path in the manifest (`maps/garage.pluto`) or the file's name without its extension
(`garage`). A map file may end in `.lua` too. The game's own map files (`.zmap`) are not placed this
way: a resource can stream them, and the game does not take them yet.

## The game's own map parts and scenery

The game's world is built from map parts: named sections it ships and shows or keeps hidden (a
building in its other state, a road that is closed, the shell of an interior a mission opens). A
resource can show or hide one for every player, and hide a single scenery object the game placed
itself (a bench, a lamp post, a fence). The server keeps what each resource asked for, every game
in the world applies it, a player who joins later too, and it is given back when the resource
stops.

```lua
-- Show a part for everyone (a placeholder name), and take a rope barrier the game placed away.
Map.SetPartShown('your_map_part', true)
Map.HideObject('prop_am_barrier_rope_01c', Vector3(-990.0, -2700.0, 20.0))
```

| Function | What it does |
| --- | --- |
| [`Map.SetPartShown(part, shown)`](ref:function/Map.SetPartShown) | Shows or hides a map part for every player. |
| [`Map.ResetPart(part)`](ref:function/Map.ResetPart) | Lets go of it: back to what another resource asked, or to the game's own. |
| [`Map.GetPartShown(part)`](ref:function/Map.GetPartShown) | Whether it is shown as resources hold it; nil when none does. |
| [`Map.HideObject(model, position)`](ref:function/Map.HideObject) | Hides one of the game's scenery objects for every player. |
| [`Map.ShowObject(model, position)`](ref:function/Map.ShowObject) | Shows it again. |
| [`Map.IsObjectHidden(model, position)`](ref:function/Map.IsObjectHidden) | Whether a resource hides it. |

- **A part** is its name or its 64-bit key. When several resources change the same part, the one
  that changed it last is what players see; when it stops or resets the part, the one before it
  is in charge again. When no running resource holds a part any more, each game puts it back as
  it was before the server first changed it: a part the game showed stays shown, a part it kept
  hidden is hidden again. A game that could not say whether it showed a part leaves it as it is.
- **A scenery object** is named the way the game places it: its model and its place, kept to the
  centimetre. Use the object's own origin (where the game puts the model), not a point on its
  surface. Objects a resource or a map file made are never taken this way. A player's game hides
  it while they are within 500 m of it. It shows again when the last resource that hid it shows
  it or stops.
- A resource whose start fails gives back what its scripts changed before it failed.
- The server keeps at most 1024 parts and 1024 hidden objects for all resources together; past
  that the call returns `false, 'limit'`.
- Map parts and hidden objects are the same in every routing bucket.

## Interiors

New interiors cannot be added in this version of the game: an interior is built by the game from
its own level files at start. Two things work today:

- **The game's own interiors and their entity sets.** An entity set is a group of props an
  interior shows or hides as one (a shop's shelves full or empty, a room furnished or bare).
  [`Interior.At(position)`](ref:function/Interior.At) names the interior at a place, and
  [`interior:SetEntitySet(set, on)`](ref:method/Interior:SetEntitySet) turns a set on or off for
  every player, a player who joins later too. The sets a resource changed go back when it stops.

  ```lua
  local shop = Interior.At(Vector3(-990.0, -2700.0, 20.0))
  shop:SetEntitySet('your_shelves_full', true)
  ```

- **A room of props.** Props placed with a map file (above) or `Object.Create`, in an empty place
  or high above the map, stand in for an interior. The game does not treat it as one: no room
  culling, and the outside's light and sound.

## The Assets class

| Function | Returns | What it says |
| --- | --- | --- |
| [`Assets.Has(name)`](ref:function/Assets.Has) | `boolean` | Whether a running resource streams it. |
| [`Assets.Info(name)`](ref:function/Assets.Info) | `table?` | Its resource, kind, size, hash and whether it replaces. |
| [`Assets.List(kind?)`](ref:function/Assets.List) | `string[]` | The names streamed, of one kind or all. |
| [`Assets.GetState(player)`](ref:function/Assets.GetState) | `string` | `ready`, `downloading`, `restart`, `refused` or `unknown`. |
| [`Assets.IsReady(player)`](ref:function/Assets.IsReady) | `boolean` | Whether every asset is live in their game. |
| [`Assets.GetProgress(player)`](ref:function/Assets.GetProgress) | `{ bytes, total }` | How much their game has. |

| Hook | Arguments | When |
| --- | --- | --- |
| [`Assets.OnReady`](ref:hook/Assets.OnReady) | `player` | Their game has every asset it can use. |
| [`Assets.OnFailed`](ref:hook/Assets.OnFailed) | `player, reason` | Their game refused them or could not finish: `declined`, `limit`, `hash`, `disk` or `build`. |

```lua
Assets.OnReady(function(player)
    player:SetPosition(Vector3(-995.0, -2705.0, 21.0))
end)

Assets.OnFailed(function(player, reason)
    print(player.Name, 'has no streamed assets:', reason)
end)
```

When the running resources' assets change (a resource with assets starts, stops or restarts
with changed files), every game downloads what is new and says again: `Assets.OnReady` comes
again for each.

## When it does not work

| What you see | Why |
| --- | --- |
| `` `assets off` in server.cfg `` when the resource starts | The server's owner set `assets off`. |
| `` `assets_replace off` in server.cfg `` | The resource lists `replace` and the server does not allow it. |
| `is not an asset file this place takes` | The extension is not in the table above (or a data file's is not `.meta`, `.xml` or `.zmt`). |
| `is refused: ...` | The file is not one the game's tools wrote, or it was cut short. |
| `the same game asset` | Two files stream one name with other content: rename one. |
| A player's state stays `downloading` | Their download is slow, or the server's download rates are low. |
| `Assets.OnFailed` with `build` | Their game is not the build ROME VI knows: nothing is given to it, to keep it safe. |
