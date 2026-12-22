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

What blocks sight are **boxes**: the ones your `server.cfg` and console put up
([`occluder`](ref:command/occluder)), and those your resources make
([`Occluder`](ref:class/Occluder)). Where there is no box, everything in range is sent, as
before. Nothing that moves or breaks blocks sight.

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

## What stays visible

| What | To whom | Why |
| --- | --- | --- |
| What the player simulates, drives or sits in | That player | Their own game runs it |
| The people in a shown vehicle, and the vehicle of a shown player | Whoever sees one | Half a car cannot be drawn |
| Anything within `visibility_near` (10 m) | Everyone that near | Footsteps, bodies that collide, thin cover |
| A player or a person who fired, for a moment after each shot | Everyone within 250 m (or the weapon's range a resource set) | Gunfire is heard, and the game makes the sound from the shooter |
| A vehicle with its engine running while it moves | Everyone within 70 m | The engine is heard, and a car must not appear in front of someone crossing a street |
| A vehicle sounding its horn or siren | Everyone within 150 m | It is heard |
| Explosions, projectiles in flight, fire | Everyone in range | They are loud and bright |
| Where a speaker is, with each frame of their voice | Everyone who hears them | A voice has a place; no player is sent for it |
| What a resource marked (`SetAlwaysShown`, `SetShownTo`, `SetSeesAll`) | As marked | Team-mates, objectives, admins |
| The player list: names and ids | Everyone | The player list, scoreboards, voice controls; no positions |

What is heard is always shown within its range, cover or not, and no setting changes that: a
player's ears tell them as much. The ranges are fixed; a resource may change how far a weapon is
heard (`Fight.SetWeaponLoudness`), for example for one with a suppressor.

A voice behind a wall is heard from where its speaker stands, without the speaker being drawn.

Players' looks and weapon attachments, where they sit, who carries whom, and vehicles' looks
follow the view too: a game is told them for what it shows, as it comes into view, and changes
only while it is shown. The phone a resource gave a player ([`phone:SetModel`](ref:method/PlayerPhone:SetModel))
is told to every game: it says nothing of where they are.

## The settings

| Command | What it does | Default |
| --- | --- | --- |
| [`set visibility on\|off`](ref:setting/visibility) | Whether boxes hide anything. `off`: everything in range is sent, as before | on |
| [`set visibility_lookahead_ms n`](ref:setting/visibility_lookahead_ms) | How far ahead the server looks, 0 to 2000 ms | 750 |
| [`set visibility_margin n`](ref:setting/visibility_margin) | How far round the eyes and round a target it tries, 0 to 10 m; doubled in a vehicle | 3 |
| [`set visibility_hold_ms n`](ref:setting/visibility_hold_ms) | How long someone stays shown after they were last in sight, 0 to 10000 ms | 1500 |
| [`set visibility_near n`](ref:setting/visibility_near) | Always shown within this, 0 to 50 m | 10 |
| [`set visibility_rays n`](ref:setting/visibility_rays) | The most sight checks one view may cost, 50 to 5000 | 600 |
| [`set hit_cover off\|log\|refuse`](ref:setting/hit_cover) | What a hit through a wall gets (below) | log |

Each can be changed on the console while the server runs.

## Boxes

```cfg
# occluder <name> <x> <y> <z> <sizeX> <sizeY> <sizeZ> [heading]
occluder warehouse -1010.0 -2690.0 25.0 40.0 30.0 15.0
occluder arena_wall_north -990.0 -2650.0 25.0 100.0 1.0 12.0 0
```

The numbers are the box's centre, its full sides in metres (`x` across, `y` along, `z` up, each
above 0 and at most 2000) and its heading in degrees. A box of `server.cfg` or the console blocks
sight in every routing bucket. The same name again replaces the box; `occluder_remove <name>`
takes it away. There may be 4096 of them, and each resource may make 4096 more of its own.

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
  boxes       2 from server.cfg and the console, 14 from resources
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
few hundred boxes and 64 players near each other it is a small part of one core.
