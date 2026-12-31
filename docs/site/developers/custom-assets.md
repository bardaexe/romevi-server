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
    manifest.toml
    server.lua
    stream/
      garage_shelf.zdr      a model
      garage_shelf.ztyp     its archetypes: what the game knows the model by
      garage_shelf.ztd      its textures
```

```toml
# manifest.toml
scripts = ["server.lua"]
```

```lua
-- server.lua
Assets.OnReady(function(player)
    print(player.Name, 'has the streamed assets')
end)

Object.Create('garage_shelf', Vector3(-995.0, -2705.0, 20.0))
```

That is all: no manifest line lists the `stream/` folder. A streamed model is spawned by its
name like one of the game's own.

Ready mods that others publish need no resource of yours: the server's owner adds them in one place, see
[Server mods](../owners/mods.md).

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
| `.dds` | `texture` | One texture, in the format every image tool writes (see [Textures](#textures)) | Checked and downloaded; given to the game once it is proven in game. |

"Checked and downloaded" means your server and its players' games handle the file fully today,
and each player's game keeps it; the step that hands it to the game waits for a check in the
game on this build, so nothing is given to the game that could break it. Write resources for
them now: they start working with a client update, without a change to your resource.

Rules for the files:

- Names: letters, digits, `_` and `-`, one extension, at most 80 characters; folders inside
  `stream/` the same, at most 8 deep. A name is the game's name for the asset: `garage_shelf.zdr`
  is the model `garage_shelf`. Case does not matter.
- No code of any kind: a file whose extension is not one of the table's stops the resource
  (`.lua`, `.dll`, `.exe`, scripts, archives of any sort).
- Each file must start with the game's resource header and be exactly as long as the header
  says. A file a tool cut short, or another kind of file renamed, stops the resource. A `.dds`
  file is checked by its own rules instead ([Textures](#textures)).
- Two files of one name and kind (in two folders) stop the resource; across resources, two
  running resources may stream the same file only when its content is the same.
- Files starting with `.` are skipped. Links are refused.

## Textures

A `.dds` file in `stream/` is one texture, named by its file: `stream/ad_summer.dds` is the
texture `ad_summer`. A model's material names its textures, so a model you stream can use
`ad_summer` as if it were one of the game's own, and so can the game's own models when you
replace one of their textures (below).

How a `.dds` differs from a `.ztd`: a `.ztd` is a texture dictionary, one file of textures that
a model names by the dictionary's name. A `.dds` is a single texture that every model finds by
the texture's own name, whatever dictionary or store it came from.

The server checks every `.dds` when the resource starts, and each player's game checks it again
before using it. A file is taken when:

- it is a flat 2D texture: no cube map, no texture array, no volume;
- its width and height are each a power of two from 4 to 4096 (4, 8, 16 ... 4096; the two may
  differ);
- its format is one of RGBA8, BGRA8 (both also as sRGB), BC1, BC3, BC7 (all three also as sRGB),
  BC4, BC5 or BC6H. Files with the older `DXT1`, `DXT5`, `ATI1` and `ATI2` headers count as BC1,
  BC3, BC4 and BC5;
- it has one level, or a whole chain of mip levels (down to 1 x 1, or until the smaller side is
  4: the game is given the levels down to 4, the smaller ones are left out);
- it fits one of the shapes the game itself uses for textures:

| Shape | Levels | Size |
| --- | --- | --- |
| Small | 1 to 8 | The whole file's texture data at most 64 KiB (256 x 256 BC3, 128 x 128 RGBA8) |
| Medium | 2 to 10 | The data of every level together at most 96 KiB |
| Single | 1 | At most 4 MiB (2048 x 2048 BC7 or BC3, 4096 x 2048 BC1, 1024 x 1024 RGBA8) |
| Large | A whole chain | Its third level holds at least 64 KiB (512 x 512 RGBA8 and up, 1024 x 1024 BC7 and up, 2048 x 2048 BC1 and up) |

The sizes count the room a texture takes in the game, which is its data for every square
texture and for most others. A very narrow one takes more: the game lays a texture out in
blocks of 32 to 128 texels a side (by format), so 4 x 1024 RGBA8 takes as much room as
32 x 1024.

A file that fits none stops the resource with a line that says what would: save it without
mip levels, with them, or in a smaller format (BC7, then BC1). `romevi-server asset check
<resource>` prints each texture's size, format, levels and shape, so you can see it before you
start the server.

What to choose: BC7 (or BC1 when it need not be sharp) with mip levels for anything seen at a
distance; one level for signs, screens and decals seen up close.

## Replacing the game's own assets

A streamed file with the name of one of the game's own adds nothing until you list it in
`replace`:

```toml
# manifest.toml
replace = ["prop_bench_01a.ztd"]
```

Then it stands in for the game's own in every player's game. An asset the game already has
loaded when the file arrives is replaced after the player's next restart of the game; their
state is then `restart` (see below). A server can forbid replacing with
`replace = false` under `[assets]`.

Textures replace in two ways. A streamed `.dds` listed in `replace` stands in for the game's
texture of its own name (`replace = ["road_sign_a.dds"]`). And a script can make any texture
show a streamed one, by the texture's name or by its 64-bit key:

```lua
-- stream/ad_summer.dds is in this resource.
Textures.Replace('billboard_generic_04', 'ad_summer')
Textures.Replace(0x8475FFE1A34541A3, 'ad_summer')
Textures.Restore('billboard_generic_04')
```

| Function | What it does |
| --- | --- |
| [`Textures.Replace(original, texture)`](ref:function/Textures.Replace) | Shows a streamed texture wherever `original` is named, in every player's game; `false` (with a line in the console) when no running resource streams `texture`, `assets_replace off` forbids it, or 4096 replacements are kept already. |
| [`Textures.Restore(original)`](ref:function/Textures.Restore) | Takes this resource's replacement back. |
| [`Textures.GetReplacement(original)`](ref:function/Textures.GetReplacement) | The streamed texture standing in for it now, or `nil`. |
| [`Textures.GetReplacements()`](ref:function/Textures.GetReplacements) | Every replacement in force, with the resource that set it. |
| [`Hash.Texture(name)`](ref:function/Hash.Texture) | A texture's 64-bit key, the number `Textures.Replace` also takes. |

The server keeps the replacements and sends them to every game, a game that joins later too. A
replacement belongs to the resource that set it and goes when that resource stops; when two
resources replace the same texture, the last one wins while it runs. A texture the game shares
between several of its images changes on all of them.

A replacement shows on what the game loads after it arrives: something already on screen may
keep its old texture until the game loads it again (for example after the player went away and
came back).

## Data files

Data files stand in for one of the game's own data files, named by the game's name for it:

```toml
# manifest.toml
[[data_files]]
file = "data/handling.meta"
as = "common:/data/handling.meta"

[[data_files]]
file = "data/shelf.zmt"
as = "garage/shelf"
```

Each `[[data_files]]` begins the table of one more file. Write them below the manifest's other keys.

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
| New archetype files (`.ztyp`) in a player's game | About 17,500 | |

ROME VI gives the game 16,384 more places for archetype files than it has by itself (7,500, of
which its own files take about 6,300): as many as one server may stream files. Each new archetype
file takes a place until the game is closed, also after the player went on to another server; one
that replaces a file of the game's own takes none. When no place is free the file is refused
(`Assets.OnFailed` hears `limit`): its models do not appear, and the resource's other files still
go. The server prints how many archetype files a resource has when it starts, and `asset check`
does too.

The added places are there in a game that was started into a server. One that was started for the
story has only its own, about 1,200 free: the player is told to start the game again into your
server when that is not enough.

The game also has room for 55,000 models in all, its own included; about 23,000 were free when we
looked. That limit is the game's as it is, so a map of many thousand models may still be too much.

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
3 files, 0.6 MiB; archetype files: 1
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
5. Streamed textures are laid out the way the console's graphics hardware keeps them and
   written into a texture store on the player's disk, beside the downloaded files: one store
   for each new set of textures, which the next run of the game reuses. The game loads the store
   with its own loader, and a small table of names tells it which texture each name shows.
   One run of the game loads up to 16 new stores; after that its state is `restart` until the
   player restarts it.

Players are asked before a server's files are downloaded, with their size, and can join without
them; they can also refuse every server's in the launcher's settings. A player whose game took
none reports `declined`; your resource decides what that
means, for example by keeping them out of a place that needs the assets.

The game does not spawn an entity whose model it does not have yet: other players see it, and
the player sees it as soon as their game has the files.

## Map placements

A map file places props the server keeps in the world: list it under
[`maps`](ref:manifest/maps), and it returns its placements. Nothing else runs in it.

```toml
# manifest.toml
scripts = ["server.lua"]
maps = ["maps/garage.lua"]
```

```lua
-- maps/garage.lua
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
| [`Map.GetObject(name, index)`](ref:function/Map.GetObject) | The object of one placement (from 1, in the file's order); nil when it is gone. |
| [`Map.Restore(name, index?)`](ref:function/Map.Restore) | Brings one placement, or all of them, back as the map has it; how many changed. |

A placement keeps its index when another is deleted, so a script can change one prop and later put
it back without unloading the map. `Map.Restore` makes a prop that is gone again (it counts toward
the entity limit as loading does), and puts one that moved back at its placement, upright, frozen as
placed and solid; a prop already in place is left alone.

```lua
-- A floor that falls and comes back: one tile of `maps/floor.lua` drops, and returns later.
local BACK_AFTER_MS = 5000

local function drop(index)
    local tile = Map.GetObject('floor', index)
    if not tile then return end
    tile:SetFrozen(false)
    Timer.After(BACK_AFTER_MS, function()
        Map.Restore('floor', index)
    end)
end
```

`name` is the path in the manifest (`maps/garage.lua`) or the file's name without its extension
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

## Maps far from the game's own world

A map does not have to stand on the game's own land. Every place the server takes (a spawn, a
teleport, a placement, a hidden object, what players' games report of where they and their
vehicles are) may be up to 30,000 m from the map's centre on each axis, east, north or both. The
game itself ends at 32,768 m, and the space between is kept so that the camera's view never
reaches past the game's edge.

A resource whose map is out there says which box it fills, once, when it starts:

```lua
-- An island far out at sea: from its low corner to its high corner, in metres.
Map.SetBounds(Vector3(27000, -29000, -50), Vector3(29500, -26000, 800))
```

| Function | What it does |
| --- | --- |
| [`Map.SetBounds(low, high)`](ref:function/Map.SetBounds) | Says which box this resource's map fills, for every player's game; set again, it replaces it. |
| [`Map.ClearBounds()`](ref:function/Map.ClearBounds) | Takes it back. |
| [`Map.GetBounds()`](ref:function/Map.GetBounds) | This resource's box, as its low and high corners. |
| [`Map.GetAllBounds()`](ref:function/Map.GetAllBounds) | Every running resource's box. |

- One box per resource, at most 32 for all resources together; past that `Map.SetBounds` returns
  `false, 'limit'`. Each corner is on the map, and `low` is at or under `high` on every axis.
- The server tells every player's game the boxes, a player who joins later too, and a box goes
  when its resource stops. They are the same in every routing bucket.
- A box changes nothing the server allows or refuses: places outside it are taken as before. It is
  for players' games: the game has rules of its own that end at the edge of its world, and the
  boxes say where a server's map reaches past it.

While a box reaches outside the game's own world (seen from above), every player's game holds two
of those rules off:

- **Thrown and fired things live there.** The game takes away a grenade, a rocket or a thrown item
  that leaves its own world. It lets them live in the declared maps too, with 1,000 m around each.
- **No out-of-bounds death.** The game has a rule that kills a player whom it has counted out of
  its world for a minute, and changes the car they sit in. It can't count a player out meanwhile.

Both go back to the game's own when no such box is declared, when the resource stops and when the
player leaves the server. A box within the game's own world changes nothing in the game. Each
player's game checks first that it is the build these rules were read from; on another build it
leaves them as the game has them and says so in its log.

What a far map is made of today: [placements](#map-placements) of the game's models and of the
models a resource streams. The game's own map files (`.zmap`) and their collision (`.zbn`) can be
streamed, but the game is not given them yet, so they do not appear. The game's own land and sea
stay where they are: a box neither hides the game's own map nor moves the sea's height.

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
| `` enabled = false under [assets] in server.toml `` when the resource starts | The server's owner turned streamed assets off. |
| `` replace = false under [assets] in server.toml `` | The resource lists `replace` and the server does not allow it. |
| `is not an asset file this place takes` | The extension is not in the table above (or a data file's is not `.meta`, `.xml` or `.zmt`). |
| `is refused: ...` | The file is not one the game's tools wrote, or it was cut short. |
| `the same game asset` | Two files stream one name with other content: rename one. |
| A player's state stays `downloading` | Their download is slow, or the server's download rates are low. |
| `Assets.OnFailed` with `limit`, and some streamed models do not appear | The player's game has no room for another archetype file, perhaps after other servers with many: they start the game again, and you put the archetypes in fewer `.ztyp` files. |
| `Assets.OnFailed` with `build` | Their game is not the build ROME VI knows: nothing is given to it, to keep it safe. It is also what a game says when it would not load a texture store. |
| `is refused: it is not a DDS file` | The `.dds` is another kind of file renamed, or was cut short. |
| `is refused: ... save it without mip levels` (or another advice) | The texture fits none of the shapes of [Textures](#textures): do what the line says. |
| `Textures.Replace: no running resource streams ...` | The texture's `.dds` is not in a running resource's `stream/` folder, or its name differs. |
| A player's state is `restart` after many texture changes | Their game loaded 16 new texture stores in this run; the rest come after a restart. |
| A replaced texture shows the old picture | It was on screen before the replacement arrived; it changes when the game loads it again. |
