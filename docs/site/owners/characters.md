---
title: Players' characters
description: The built-in character screen, where a new player chooses a face, a body and clothes; turning it off, changing it, and removing players' kept skins.
audience: owners
order: 5
section: Configuration
---

# Players' characters

On a ROME VI server, a new player does not have to play as the game's story character. The
server has a **character screen** built in: before their first spawn, a new player chooses a
face, skin, hair, a beard or make-up, the body's shape, tattoos and clothes, for a male or a
female body. Done puts them into the world as that person, and everyone sees them so.

The server keeps each player's skin in its own database, `db/world.sqlite`, under their portal
account. Skins belong to the server: another server never sees them, and the portal keeps none.
When they come back they are that person again, made before they spawn: no screen the second
time.

## Every style, on both bodies

The screen offers every style the game has, on both bodies: the hair, beards, eyebrows and
their colours, make-up, tattoos, piercings, grills and nails of the other body and of the
city's people, beside the screen's own picks. A woman may wear a beard and a man make-up.
Styles that are copies of one another are listed once.

- The chips above a list sort it: **This body** (made for the body chosen), **Other body**,
  or **All**. Random leaves out styles made for the other body.
- Tattoos have more places (face, hands, sides and more), and a **Details** tab holds
  piercings, grills, nails, toenails and more styles.
- The face, the skin, the body's shape and the clothes stay each body's own.
- A style made for the other body is fitted to the body that wears it where the game has the
  same style for both (some hairstyles, eyebrows, lashes and the grills). Others are worn as
  they are and may sit a little off: a hairstyle made for a woman on a man's head, for one.
- Some styles are only worn by people of the city. The player's game loads one such person's
  clothes first (without making the person), which can take a few seconds the first time;
  everyone who sees the player does the same.

To offer each body only the screen's own picks, set `Config.EveryStyle = false` in a copy of
the screen (below).

## On by default

The screen needs nothing in `server.cfg` and no `ensure` line: it starts first of all, before
the resources `server.cfg` starts. It does not put players into the world: your server still
needs a resource that spawns them (a game mode, a spawn resource). Its spawn waits while a new
player chooses, and goes out when they are done.

To have players start as the story character instead, or as your own resource makes them:

```cfg
set character_creator off
```

| Command | What it does | Console |
| --- | --- | --- |
| [`set character_creator on\|off`](ref:setting/character_creator) | The built-in character screen. On when not set | restart |

With the screen off, the skins the server kept are still put on players when they come back:
remove them with `skin_clear` (below).

## Opening the screen for a player

An admin opens the screen for anyone on the server with `/character <id>` in the game's chat or
`character <id>` on the console; the player can then change their skin, or close the screen by
holding Escape. A new player cannot close it: Done is the way out.

## Removing kept skins

| Console | What it does |
| --- | --- |
| [`skin_clear <player id>`](ref:command/skin_clear) | Removes the skin kept for the account of a player on the server now (`players` lists their ids). |
| `skin_clear all` | Removes every kept skin, also those of players who are not on. |

The players affected are the story character at their next join, and see the screen again if
it is on. Someone on the server now keeps their skin until they leave.

## Changing the screen

The screen is a resource like any other, carried inside the server program. To change its
words, the skins it offers or its page, write it out into your resources folder:

```text
romevi-server export-resource character
```

That creates `resources/character`, which then runs in place of the built-in screen (it starts
first as before, without an `ensure` line). A resource named `character` from the portal does
the same. Delete the folder to go back to the built-in screen; a server update brings a new
built-in screen, but not into a copy you wrote out.

In `config.lua` of the copy:

- `Config.OnJoin`: `false` stops the screen for new players; `/character` still opens it.
- `Config.Drop`: pieces nobody may choose, by their hash.
- `Config.EveryStyle`: `false` offers each body only the screen's own picks, not every style of
  the game.
- `Config.Spot`: a fixed place where the person shown stands, instead of in front of the camera.
- `Config.Text`: the words.

The screen is XEL's character creator (by Xeltax), adapted for ROME VI, under the
LGPL-3.0-or-later: you may change it and hand on your copy, under the same licence. Its list of
every style (`every_style/styles.lua`) comes from ExtendedShops (by iMex6K) and is under the
GPL: a copy you hand on with it carries that file under the GPL. Its `LICENSE.md` says what
each asks.
