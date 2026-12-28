---
title: Visibility and cover
description: What a player's game is not sent because they cannot see it, the boxes that block sight, and hits and explosions through walls.
audience: owners
order: 6
section: Configuration
---

# Visibility and cover

A cheat that draws other players through walls can only draw what the game was sent. So the
server does not send a game what its player cannot see: a player behind a wall is left out of
that game's view, exactly as a player far away is. The game filters nothing; it simply never
has the data.

What blocks sight are **boxes**: the ones your `server.toml` and the console put up
([`occluder`](ref:command/occluder)), and those your resources make
([`Occluder`](ref:class/Occluder)), and the **occlusion map**: the game world's hills, walls,
floors and roofs, baked from the game (below). Where neither blocks, everything in range is
sent, as before. Nothing that moves or breaks blocks sight.

## On doubt, the server shows

A player wrongly hidden is an invisible enemy who can shoot; a player wrongly shown is only what
every server sent before. So the server shows whenever it is not sure:

- "In view" is line of sight, not where the camera faces: a turn is faster than a round trip.
- It looks from round the player's eyes (the third-person camera, a few metres before a
  corner), at points round the target (its size), and again where both will be a moment later
  (`visibility_lookahead_ms`). Someone about to come round a corner is already shown.
- Once seen, a player stays shown for a while (`visibility_hold_ms`).
- Everything within `visibility_near` metres is always shown: footsteps, collisions, thin cover.
- What a player drives, simulates or sits in, the vehicle of a shown player and the people in a
  shown vehicle are always shown.
- When the server has no time left in a view (`visibility_rays`), what it did not check is
  shown.
- A spectator is judged from the camera a resource gave them: one who follows a player sees
  what that player sees, no more.

## What stays visible

| What | To whom | Why |
| --- | --- | --- |
| What the player simulates, drives or sits in | That player | Their own game runs it |
| The people in a shown vehicle, and the vehicle of a shown player | Whoever sees one | Half a car cannot be drawn |
| Anything within `visibility_near` (10 m) | Everyone that near | Footsteps, bodies that collide, thin cover |
| A player or a person who fired, for a moment after each shot | Everyone within 250 m (or the weapon's range a resource set) | Gunfire is heard, and the game makes the sound from the shooter |
| A vehicle with its engine running while it moves | Everyone within 70 m | The engine is heard, and a car must not appear in front of someone crossing a street |
| A vehicle sounding its horn or siren (not a siren with its sound off) | Everyone within 150 m | It is heard |
| Explosions, projectiles in flight, fire | Everyone in range | They are loud and bright |
| Where a speaker is, with each frame of their voice | Everyone who hears them | A voice has a place; no player is sent for it |
| What a resource marked (`SetAlwaysShown`, `SetShownTo`, `SetSeesAll`) | As marked | Team-mates, objectives, admins |
| What a resource hid (`SetHidden`) | Only who it is shown to by name, and who sees all | Admins who watch unseen |
| The skins resources gave the people they made (`ped:SetSkin`) | Everyone | Each game dresses its copy the moment it comes into view; an id and clothes, no positions |
| The player list: names and ids | Everyone | The player list, scoreboards, voice controls; no positions |

What is heard is always shown within its range, cover or not, and no setting changes that: a
player's ears tell them as much. The ranges are fixed; a resource may change how far a weapon is
heard (`Fight.SetWeaponLoudness`), for example for one with a suppressor.

A voice behind a wall is heard from where its speaker stands, without the speaker being drawn.

Players' looks and weapon attachments, where they sit, who carries whom, who is attached to what
([`player:AttachTo`](ref:method/Player:AttachTo)), and vehicles' looks follow the view too: a game
is told them for what it shows, as it comes into view, and changes only while it is shown. The phone a resource gave a player ([`phone:SetModel`](ref:method/PlayerPhone:SetModel))
is told to every game: it says nothing of where they are.

## The settings

| Command | What it does | Default |
| --- | --- | --- |
| [`visibility.enabled = true\|false`](ref:setting/visibility) | Whether boxes hide anything. `off`: everything in range is sent, as before | `true` |
| [`visibility.lookahead_ms = n`](ref:setting/visibility_lookahead_ms) | How far ahead the server looks, 0 to 2000 ms | 750 |
| [`visibility.margin = n`](ref:setting/visibility_margin) | How far round the eyes and round a target it tries, 0 to 10 m; doubled in a vehicle | 3 |
| [`visibility.hold_ms = n`](ref:setting/visibility_hold_ms) | How long someone stays shown after they were last in sight, 0 to 10000 ms | 1500 |
| [`visibility.near = n`](ref:setting/visibility_near) | Always shown within this, 0 to 50 m | 10 |
| [`visibility.rays = n`](ref:setting/visibility_rays) | The most sight checks one view may cost, 50 to 5000 | 600 |
| [`visibility.hit_cover = "off"\|"log"\|"refuse"`](ref:setting/hit_cover) | What a hit through a wall gets (below) | log |

Each can be changed on the console while the server runs. The map's settings are read when the
server starts:

| Command | What it does | Default |
| --- | --- | --- |
| [`visibility.occlusion_map = "file"`](ref:setting/occlusion_map) | Your own baked map, beside `server.toml` unless the path says otherwise | `occlusion.rvo` |
| [`visibility.occlusion_published = true\|false`](ref:setting/occlusion_published) | Without a map of your own, take the one ROME VI publishes | `true` |
| [`visibility.cache_mb = n`](ref:setting/visibility_cache_mb) | Room for the map's shared cache of sight checks, 0 to 1024 MB (0: none) | 64 |

## The occlusion map

Boxes are walls you place. The occlusion map is the whole game world's: per 2 m column the
lowest ground (below it is solid), and per 2 m cell which of its faces a wall, a floor or a roof
closes. A player behind a hill, inside a building or under a bridge deck is hidden from those who
cannot see them without you placing a box. It is only heights and closed faces, never a game
file.

- **The published map.** ROME VI publishes a baked map on the portal. A server with a license
  takes it when it starts and has no map of its own (`occlusion_published on`): it checks what
  the portal says of it (the format this server reads, the game build it was baked from), then
  the file against its SHA-256, keeps it in `db/occlusion-published.rvo` and downloads it again
  only when the portal publishes a new one. The server starts at once; the map counts from the
  moment it is loaded.
- **Your own map** wins over it: put `occlusion.rvo` beside `server.toml`, or name it with
  `occlusion_map`.
- A file that is damaged, of another format or not the game build the portal names is refused
  as a whole, the log says why, and the server runs without a map: nothing is hidden by a map it
  does not have. No file is no error.

A face counts only when every check across it was blocked, so gaps a person could see through
stay open, and glass, fences and anything that moves never block. On doubt, the map is open.

## Baking your own map

The published map covers the game's world. To bake one yourself (a part of the world, or the
whole of it, from your own game):

1. Run the game with ROME VI on your own PC, joined to your own local server (a development
   server is fine), and stand somewhere quiet: the bake moves what the game loads, not your
   player.
2. Before the game starts, set two switches in the environment the launcher starts it with:
   - `ROMEVI_OCCLUSION_BAKE=<x0>,<y0>,<x1>,<y1>,<flags>,<options>`: the rectangle to bake, in
     world metres, and the sight checks' `flags` and `options`. Which values hit only the
     world's buildings and ground (not vehicles, people or doors) is found once in the game
     with the occlusion probes; the bake takes no default.
   - `ROMEVI_OCCLUSION_SEE_THROUGH=<hash>,<hash>`: the materials sight goes through (glass,
     fences), as the probes report them, in hex (`0x...`) or decimal. Optional.
3. The game bakes one 128 m tile at a time: it loads the tile, waits until it is loaded, and
   checks it a few rows a frame. Each tile is written on its own in `occlusion-bake` in ROME VI's
   home folder, so a bake you stop (close the game) goes on where it stopped next time. The
   game's log says each tile.
4. When every tile is there, the tiles are joined into `occlusion-bake/occlusion.rvo`. Copy it
   beside your `server.toml` (or name it with `occlusion_map`) and restart the server.
   `romevi-server occlusion-map occlusion.rvo` checks it first, the way the server will.

Nothing is sent anywhere: the bake writes files on your PC only. The file holds heights and
closed faces, never anything of the game's files, and is stamped with your game's build; a tile
baked from another build is baked again.

## Boxes

```toml
[visibility.occluders.arena_wall_north]
center = [-990, -2650, 25]
size = [100, 1, 12]
heading = 0

[visibility.occluders.warehouse]
# occluder <name> <x> <y> <z> <sizeX> <sizeY> <sizeZ> [heading]
center = [-1010, -2690, 25]
size = [40, 30, 15]
```

The numbers are the box's centre, its full sides in metres (`x` across, `y` along, `z` up, each
above 0 and at most 2000) and its heading in degrees. A box of `server.toml` or the console blocks
sight in every routing bucket. The same name again replaces the box; `occluder_remove <name>`
takes it away. There may be 4096 of them, and each resource may make 4096 more of its own, up to
16384 from all resources together: every player's view is tested against the boxes each tick, so
their number stays bounded however many resources run. A resource that asks for one past that
gets an error until a box is deleted or a resource that made some stops; boxes already made are
never taken away for it.

Put a box inside a wall, a little thinner than the wall itself: a box that sticks out past a
corner hides a player who could be seen. A box over a door or a window hides whoever is behind
it; leave openings open.

## Hits and explosions through walls

The server judges every hit (see [`set hit_rewind_ms`](ref:setting/hit_rewind_ms)). With boxes
up, it also checks two things:

- **Unseen**: the target was not in the shooter's game's view, now or lately. An honest game
  cannot hit someone it was never sent.
- **Cover**: no line from round the shot's origin reaches the target past the boxes.

`hit_cover` says what such a hit gets:

| Value | What happens |
| --- | --- |
| `off` | Nothing is checked |
| `log` (default) | The hit counts, and is logged on the `player` topic and counted in `visibility` |
| `refuse` | The hit is refused, as any other hit the server does not believe |

`refuse` is where this is going. It stays `log` until it is checked in the game which thin walls
and fences the game's bullets pass through: a box over a wall a bullet passes would refuse a
fair hit. Watch the log with `log` first, then switch.

**Explosions respect walls.** A player a box shields from an explosion is not hurt by it. On
doubt the explosion hits: only a box between the centre and every point round the player
shields them. Nothing is shielded with `hit_cover off` or without boxes.

## Checking it on the console

```text
romevi › visibility
  visibility  on  (look-ahead 750 ms, margin 3 m, hold 1500 ms, near 10 m, 600 rays a view)
  boxes       2 from server.toml and the console, 14 from resources
  map         the published map v3 · 8812 tiles · 96 MB · ray cache 64 MB, 52810 rays asked, 6120 marched
  last views  31 pairs shown, 6 hidden, 212 rays, 0 at the ray limit
  cover       hit_cover Log: 0 hits refused, 1 taken that refuse would refuse, 0 players shielded from explosions
romevi › visibility why 3 7
  player 7 is not shown to player 3: hidden
```

`visibility why <viewer> <target>` says why one player is shown another or not: `own` (they
drive or simulate it), `marked` (a resource said so), `coupled` (in a shown vehicle), `near`,
`loud` (heard: a shot, an engine, a horn), `held` (seen a moment ago), `clear now`, `clear
around` (from round the eyes or the target), `clear soon` (where they will be), `overdue` (not
checked in time, so shown), `hidden` or `never shown` (a resource said never). "Not judged"
means out of range, in another bucket, or nothing hides anything.

A view that often hits the ray limit (`at the ray limit` above 0) shows more than it needs to.
Raise `visibility_rays` if the server has the processor time, or use fewer, larger boxes.

## What it costs

A box is a few dozen bytes. Each view checks only the players and entities in range against
the boxes near them, and a pair that was just checked is not checked again for a while. With a
few hundred boxes and 64 players near each other we expect a small part of one core.

The map takes memory once, when it is loaded: about 8 KB for each 128 m tile of land, plus about
1.5 KB for each 2 m layer of buildings in it. We expect 60 to 150 MB for the whole map; the log
and `visibility` say the real figure. The cache takes what `visibility_cache_mb` gives it. Open
land is crossed a whole tile at a time, and the checks round a pair are shared through the cache
by every player near the same place.

These are estimates, not measurements: with the map, a few percent of one core for 64 players
near each other, and the work of one to two cores for 2048 players with every view full and
everyone moving, which is more than the one thread that does it today can give. `visibility_rays` caps each view, so a loaded server shows a
little more instead of falling behind.
