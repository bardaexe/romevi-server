---
title: Characters
description: Players' skins: a face, a body and clothes made by the server and kept by each server for each account, the spawn hold for a screen of your own, the preview person, and the built-in character screen.
audience: developers
order: 17
section: The shared world
---

# Characters

A player can be a person of their own instead of the game's story character: a body, a face,
hair and clothes. The server decides who each player is, and their game makes that person;
every other player sees the same person. That person is a **skin**.

- A skin is a model and up to 64 **pieces**: the items of the model's own wardrobe (a head, a
  haircut, a shirt) put on it, as their 32-bit hashes or names. See the shape
  [`Skin`](ref:shape/Skin).
- The server keeps the skin a player was made in its own database, under their portal account.
  Skins belong to the server: another server never sees this one's, and the portal keeps none.
  When they join again, their game makes it before they spawn.
- Server owners have a character screen built in, on by default: a new player chooses a skin
  before their first spawn. See [The built-in character screen](#the-built-in-character-screen).

## Making a player a person

| Method | Returns | What it does |
| --- | --- | --- |
| [`player:SetSkin(skin)`](ref:method/Player:SetSkin) | `Promise` | Makes them this person, in their game and for everyone; this server keeps it for their account. |
| [`player:GetSkin()`](ref:method/Player:GetSkin) | `Skin?` | The skin they have, or nil for the game's own character. |
| [`player:ClearSkin()`](ref:method/Player:ClearSkin) | `Promise` | Back to the game's own character; the kept skin is removed. |
| [`player:PreviewSkin(skin?, position?, heading?)`](ref:method/Player:PreviewSkin) | `Promise` | Shows a person only they see, standing still. Nil removes it. |
| [`player:SetSpawnHold(held)`](ref:method/Player:SetSpawnHold) | `boolean` | Holds their spawn while your resource needs it. |

The promises resolve with a [`SkinResult`](ref:shape/SkinResult) once their game made the
person: `made`, and `missing`, the pieces the game refused (the person is made without those).
They reject with [`'gone'`](ref:reason/gone) when the player leaves first and with
[`'timeout'`](ref:reason/timeout) when their game does not answer within 60 seconds.

```lua
local SUIT = {
    model = 0xF696E2E66386F821,
    pieces = { 0xE90B86E6, 0x9656D27C, 0x9BB292B4, 0xBF43D9DD, 0x50D6B36C, 0xC9161533, 0xC3DD28E1 },
}

Command.Register('suit', function(player)
    if not player then return end
    player:SetSkin(SUIT):Then(function(result)
        if result.made then
            player:Notify('Suited up')
        end
        if #result.missing > 0 then
            print(('%s: %d pieces refused'):format(player.Name, #result.missing))
        end
    end, function(reason)
        print('no suit: ' .. reason)
    end)
end, { help = 'Puts on the suit' })
```

What to know:

- A skin's pieces belong to its model: a head of one body does not go on the other. A piece
  the model does not have is refused and listed in `missing`; the rest is made.
- Styles (hair, beards, brows, make-up, tattoos, piercings, grills, nails) of the other body
  and of the city's people go on any model: see [Every style on every body](#every-style-on-every-body).
- A whole person needs the pieces of a face (head, eyes, teeth, upper and lower body) and
  clothes. A skin with only a hat is a person with only a hat.
- Two changes are at least 8 seconds apart in a player's game. A newer skin replaces one not
  made yet: the older promise resolves with `made = false`.
- A skin raises an error at once when it is no skin: no model, more than 64 pieces, a piece 0
  or the same piece twice.
- A player without a portal account keeps their skin for this visit only.
- The console's [`skin_clear`](ref:command/skin_clear) removes kept skins, for one player on
  the server or all. The players affected are the story character at their next join.

## Every style on every body

The game keeps many styles only while a person of the city who wears them is around, and makes
each style's 3D model for one body. ROME VI's games handle both for every skin, whichever
resource made it:

- A piece of a skin that only people of the city wear is brought in first: the game loads one
  such person's clothes without making the person, then puts the skin on. That can take a few
  seconds the first time; a skin waits at most ten seconds for it, then is made with what is
  there, and what did not come is in `missing`.
- On the two bodies of the character screen (`0xF696E2E66386F821`, `0xF78BB15D0A04C78B`) and on
  the two story characters, a style made for the other body is fitted to the body that wears
  it where the game has the same style for both: some hairstyles, eyebrows, lashes, the grills.
  Others are worn as they are and may sit a little off.
- The game keeps one fit of a style at a time: while a person of one body wears a style fitted
  for them, a person of the other body wearing the same style at the same time sees it as made.

## A screen before the spawn

A screen of your own before a player enters the world (a character screen, rules to accept)
holds their spawn: [`player:SetSpawnHold(true)`](ref:method/Player:SetSpawnHold). While any
resource holds a player, a spawn ordered for them waits, whichever resource ordered it, and goes
out once every resource let go. A hold goes by itself when its resource stops, when the player
leaves and when their game reconnects.

A player whose skin is kept for their account waits up to 20 seconds for their game to make it
before their spawn goes out, so nobody sees the story character first.

## A preview person

[`player:PreviewSkin(skin, position, heading)`](ref:method/Player:PreviewSkin) shows a person
in that player's game only, standing still at `position` and turned to `heading` (degrees). A
new preview replaces the one before; the new person is made before the old one goes, so it
does not blink. Without `position`, it stands where the player stands. The preview goes when
your resource stops.

```lua
local function showBeside(player, skin)
    local at = player:GetPosition()
    if not at then return end
    player:PreviewSkin(skin, Vector3(at.x + 1.5, at.y, at.z), 180)
end
```

## The built-in character screen

The server carries a resource of its own, `character`: XEL's character creator, adapted for
ROME VI. It runs first of all, unless the owner sets
[`set character_creator off`](ref:setting/character_creator) in `server.cfg`.

- A player who joins without a skin is held and sees the screen: the face, skin, hair, beard,
  make-up, the body's shape, tattoos, piercings, grills, nails and clothes, for a male or
  female body. Done makes them that person and lets their spawn go.
- It offers every style of the game on both bodies, the other body's and the city's people's
  beside its own picks (`Config.EveryStyle`; the face, skin, shape and clothes stay each
  body's own).
- A player with a skin is not held and sees nothing.
- An admin opens the screen for a player with `/character <id>`.
- Its scripts use only the methods on this page, an [in-game function](in-game-functions.md)
  for the stage (the player's own person hidden, the person shown in front of the camera) and
  a [page](pages.md).

To change it, the owner writes it out: `romevi-server export-resource character` puts it in
`resources/character`. A resource of that name, in the resources folder or from the portal,
runs in place of the built-in one. Its code is under the LGPL-3.0-or-later, and its list of
every style (`every_style/styles.lua`, from ExtendedShops by iMex6K) under the GPL (its
`LICENSE.md` says what each asks of a changed copy you hand on).

Your own game mode needs nothing for it: its spawn waits until the player is done. A resource
that makes players' skins itself (a job's uniform, a game mode with teams) calls
`player:SetSkin`; the newest skin is the one kept.
