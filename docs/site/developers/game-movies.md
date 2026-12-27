---
title: Game movies
description: Draw a resource's Scaleform movie over the game with the game's own UI player, from an in-game function, and drive its texts and frames.
audience: developers
order: 17
section: In players' games
---

# Game movies

The game draws its own HUD, phone and menus with a built-in UI player for Scaleform movies. A
resource can have it draw **movies of its own** over the game: a speedometer, a score, a strip
of notices. Such a movie looks like the game's UI, stays sharp at any resolution, and is drawn
by the game in its own frame, so it costs far less than a page.

A game movie holds shapes, text fields, fonts, images and frames, and **no script**. Everything
it does, an in-game function tells it: set a text, send a clip to a frame, read a value back.

| Use | For |
| --- | --- |
| A game movie | Something small that is always on: a gauge, a counter, a label |
| A [page](pages.md) | Menus, shops, forms, anything clicked or typed into, anything from the web |
| A [page in the world](world-pages.md) | A sign or a screen in the world |

## The manifest

```lua
scripts { 'server.pluto' }

gfx_movie 'hud/speed.gfx'
```

[`gfx_movies`](ref:manifest/gfx_movies) (or `gfx_movie` for one) names the movie files, `.gfx`
or `.swf`. They need not be in `files` too. Players download them with the resource's other
files. `Gfx.Create` waits for them: a function run for everyone starts as soon as a player joins,
and its movie shows once the files are there.

## Showing one

```lua
local Speedometer = InGameFunction(function()
    local speed = Gfx.Create('hud/speed.gfx', { x = 0.78, y = 0.82, width = 0.2, height = 0.09 })
    while true do
        local ped = Native.Player.PLAYER_PED_ID()
        local now = math.floor(Native.Entity.GET_ENTITY_SPEED(ped) * 3.6)
        speed:Set('speed.text', tostring(now))
        speed:Call('bar.gotoAndStop', math.max(1, math.min(30, now // 7)))
        Thread.Wait(100)
    end
end)

Speedometer:RunForAll()
```

| Call | What it does |
| --- | --- |
| [`Gfx.Create(file, options?)`](ref:function/Gfx.Create) | Shows one of the resource's `gfx_movies`. `x`, `y`, `width`, `height` are parts of the screen (0 to 1); none fills the screen. `order` (0 to 1000) puts it over movies of a lower order. |
| [`gfx:Set(path, value)`](ref:method/Gfx:Set) | Sets a variable or property under the movie's root: `speed.text` is the text of the text field named `speed`. |
| [`gfx:Get(path)`](ref:method/Gfx:Get) | Reads one back, at once. |
| [`gfx:Call(path, ...)`](ref:method/Gfx:Call) | Calls a method: `bar.gotoAndStop` sends the clip named `bar` to a frame. Returns what the method returns. |
| [`gfx:Place(options)`](ref:method/Gfx:Place) | Moves or resizes it. |
| [`gfx:Show(shown)`](ref:method/Gfx:Show) | Hides or shows it; what was set stays. |
| [`gfx:Delete()`](ref:method/Gfx:Delete) | Removes it. |

Paths are names joined by dots, each of letters, digits and `_`: the instance names you gave the
text fields and clips on the movie's stage, then the property or method. Values are nil,
booleans, numbers and texts of up to 1024 bytes.

A movie belongs to the run that made it: it goes when the run ends or the resource stops. If the
game rebuilds its UI (a new resolution), every movie is made again, and what was last placed,
shown and set in it is put back.

## What a movie must be

The server reads every movie when the resource starts and refuses the resource, naming the tag
and its place in the file, unless the movie is:

- **uncompressed**: the file starts with `GFX` or `FWS` (a Scaleform or plain SWF header); a
  compressed one starts with `C` or `Z`;
- **for ActionScript 3**: its first tag is `FileAttributes` with the ActionScript 3 flag set, or
  its second after an exporter's own `ExporterInfo`
  (the game's player has no ActionScript 2), though it holds no ActionScript at all;
- **without script**: no `DoAction`, `DoInitAction` or `DoABC` tag, no button with actions
  (`DefineButton` with an action list, `DefineButton2` with conditions), no placement with clip
  actions;
- **self-contained**: no `DefineBinaryData`, no image, gradient or sound kept as an outside file;
  imports only from the game's font library (`gfxfontlib.swf`) and icon movie
  (`gamepad_icons.gfx`);
- **small**: at most 1 MiB, and the resource's movies 2 MiB together.

The game checks each movie again before it loads it.

Everything else a movie may hold: shapes (`DefineShape` 1 to 4), embedded fonts (`DefineFont2`,
`DefineFont3`), text fields (`DefineEditText`, `DefineText`), bitmaps inside the file, sprites
(`DefineSprite`) with frames, placements by name (`PlaceObject2`, `PlaceObject3`), frame labels
and exports. Give every text field and clip you want to drive an **instance name**; that name is
the first part of its path.

## Making a movie

Any tool that writes such a file will do; there is no one tool to name. What matters is what it
writes:

- Draw the stage, give the text fields and clips instance names, and leave out every script and
  every button action. Set the movie to ActionScript 3 even though it has no code.
- Embed the fonts the text fields use (only the characters you need keeps the file small), or
  import one of the game's fonts from `gfxfontlib.swf`.
- Save it uncompressed. A tool that only writes compressed SWF files (`CWS`) can still be used if
  another step stores the file uncompressed: the bytes after the 8-byte header are the same tags,
  inflated.
- Write a movie from a script: the format is plain, and the `gfx-hud` example that comes with the
  server builds its movie with a short Python script, from rectangles and a block font, so it
  can be read and changed.

Start the resource on a test server after each change: the console says exactly which tag of
which movie is refused.

## Limits

- A run shows at most 2 movies at once, and a game at most 4, all resources together.
- A movie takes at most 30 calls (`Set`, `Get`, `Call`, `Place`, `Show`) a frame; more raise, so
  spread them over `Thread.Wait(0)`.
- Movies cannot be clicked, receive no keys, and are not drawn in the world.

## When something is wrong

- `Gfx.Create` raises outside a run, past a limit, for an option it does not know, and for a file
  that is not one of the resource's `gfx_movies`. A movie the game itself refuses raises with the
  game's reason. While the resource's files are on their way to the player it waits, for 5 minutes
  at most, then it raises.
- `gfx:Set` raises when the movie has nothing at that path to set; `gfx:Get` and `gfx:Call`
  return nil.
- A call on a deleted movie raises "this movie was deleted".
