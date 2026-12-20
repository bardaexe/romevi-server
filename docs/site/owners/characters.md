---
title: Players' skins
description: What the server keeps of players' skins (the person each player is), where, how to remove kept skins, and what changed now that the server carries no character screen.
audience: owners
order: 5
section: Configuration
---

# Players' skins

On a ROME VI server a player can be a person of their own instead of the game's story
character: a body, a face, hair, clothes and tattoos. That person is a **skin**. The server
carries no character screen: your resources give players their skins (a character screen of
your own, a job's uniform, a game mode's teams). Without one, players are the game's own
character.

## What the server keeps

Once a resource made a player a person, the server keeps that skin in its own database,
`db/world.sqlite`, under the player's portal account. When they come back, it is made again
before they spawn. Skins belong to the server: another server never sees them, and the portal
keeps none. A player without a portal account keeps their skin for this visit only.

## Removing kept skins

| Console | What it does |
| --- | --- |
| [`skin_clear <player id>`](ref:command/skin_clear) | Removes the skin kept for the account of a player on the server now (`players` lists their ids). |
| `skin_clear all` | Removes every kept skin, also those of players who are not on. |

The players affected are the game's own character at their next join, until a resource gives
them a skin again. Someone on the server now keeps their skin until they leave.

## If your server used the built-in character screen

Earlier versions of the server carried a character screen of their own, on by default. It is
gone:

- A `set character_creator on` or `off` line in `server.cfg` is skipped with a note in the log;
  remove the line.
- Players who chose a skin keep it: it is still in `db/world.sqlite` and made before each spawn.
- New players are the game's own character until a resource gives them a skin.
- If you wrote the screen out into your resources folder (`resources/character`), that copy is
  an ordinary resource now: start it with `ensure character` in `server.cfg`, as any other. It
  keeps working and keeps its own licences.

Resource authors find how skins are made, where the pieces are listed and an example resource
in [Characters and clothing](../developers/characters.md).
