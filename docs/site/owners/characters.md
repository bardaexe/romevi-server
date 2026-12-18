---
title: Players' characters
description: The built-in character screen, where a new player chooses a face, a body and clothes; turning it off, changing it, and removing players' kept looks.
audience: owners
order: 5
section: Configuration
---

# Players' characters

On a ROME VI server, a new player does not have to play as the game's story character. The
server has a **character screen** built in: before their first spawn, a new player chooses a
face, skin, hair, a beard or make-up, the body's shape, tattoos and clothes, for a male or a
female body. Done puts them into the world as that person, and everyone sees them so.

The server keeps each player's look for their portal account, in `db/world.sqlite`. When they
come back they are that person again, made before they spawn: no screen the second time.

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

With the screen off, the looks the server kept are still put on players when they come back:
remove them with `look_clear` (below).

## Opening the screen for a player

An admin opens the screen for anyone on the server with `/character <id>` in the game's chat or
`character <id>` on the console; the player can then change their look, or close the screen by
holding Escape. A new player cannot close it: Done is the way out.

## Removing kept looks

| Console | What it does |
| --- | --- |
| [`look_clear <player id>`](ref:command/look_clear) | Removes the look kept for the account of a player on the server now (`players` lists their ids). |
| `look_clear all` | Removes every kept look, also those of players who are not on. |

The players affected are the story character at their next join, and see the screen again if
it is on. Someone on the server now keeps their look until they leave.

## Changing the screen

The screen is a resource like any other, carried inside the server program. To change its
words, the looks it offers or its page, write it out into your resources folder:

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
- `Config.Spot`: a fixed place where the person shown stands, instead of in front of the camera.
- `Config.Text`: the words.

The screen is XEL's character creator (by Xeltax), adapted for ROME VI, under the
LGPL-3.0-or-later: you may change it and hand on your copy, under the same licence. Its
`LICENSE.md` says what it asks.
