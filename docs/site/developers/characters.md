---
title: Characters
description: Players' looks: a face, a body and clothes made by the server and kept for each account, the spawn hold for a screen of your own, the preview person, and the built-in character screen.
audience: developers
order: 17
section: The shared world
---

# Characters

A player can be a person of their own instead of the game's story character: a body, a face,
hair and clothes. The server decides who each player is, and their game makes that person;
every other player sees the same person. That person is a **look**.

- A look is a model and up to 64 **pieces**: the items of the model's own wardrobe (a head, a
  haircut, a shirt) put on it, as their 32-bit hashes or names. See the shape
  [`Look`](ref:shape/Look).
- The server keeps the look a player was made for their portal account, in its own database.
  When they join again, their game makes it before they spawn.
- Server owners have a character screen built in, on by default: a new player chooses a look
  before their first spawn. See [The built-in character screen](#the-built-in-character-screen).

## Making a player a person

| Method | Returns | What it does |
| --- | --- | --- |
| [`player:SetLook(look)`](ref:method/Player:SetLook) | `Promise` | Makes them this person, in their game and for everyone; kept for their account once made. |
| [`player:GetLook()`](ref:method/Player:GetLook) | `Look?` | The look they have, or nil for the game's own character. |
| [`player:ClearLook()`](ref:method/Player:ClearLook) | `Promise` | Back to the game's own character; the kept look is removed. |
| [`player:PreviewLook(look?, position?, heading?)`](ref:method/Player:PreviewLook) | `Promise` | Shows a person only they see, standing still. Nil removes it. |
| [`player:SetSpawnHold(held)`](ref:method/Player:SetSpawnHold) | `boolean` | Holds their spawn while your resource needs it. |

The promises resolve with a [`LookResult`](ref:shape/LookResult) once their game made the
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
    player:SetLook(SUIT):Then(function(result)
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

- A look's pieces belong to its model: a head of one body does not go on the other. A piece
  the model does not have is refused and listed in `missing`; the rest is made.
- A whole person needs the pieces of a face (head, eyes, teeth, upper and lower body) and
  clothes. A look with only a hat is a person with only a hat.
- Two changes are at least 8 seconds apart in a player's game. A newer look replaces one not
  made yet: the older promise resolves with `made = false`.
- A look raises an error at once when it is no look: no model, more than 64 pieces, a piece 0
  or the same piece twice.
- A player without a portal account keeps their look for this visit only.
- The console's [`look_clear`](ref:command/look_clear) removes kept looks, for one player on
  the server or all. The players affected are the story character at their next join.

## A screen before the spawn

A screen of your own before a player enters the world (a character screen, rules to accept)
holds their spawn: [`player:SetSpawnHold(true)`](ref:method/Player:SetSpawnHold). While any
resource holds a player, a spawn ordered for them waits, whichever resource ordered it, and goes
out once every resource let go. A hold goes by itself when its resource stops, when the player
leaves and when their game reconnects.

A player whose look is kept for their account waits up to 20 seconds for their game to make it
before their spawn goes out, so nobody sees the story character first.

## A preview person

[`player:PreviewLook(look, position, heading)`](ref:method/Player:PreviewLook) shows a person
in that player's game only, standing still at `position` and turned to `heading` (degrees). A
new preview replaces the one before; the new person is made before the old one goes, so it
does not blink. Without `position`, it stands where the player stands. The preview goes when
your resource stops.

```lua
local function showBeside(player, look)
    local at = player:GetPosition()
    if not at then return end
    player:PreviewLook(look, Vector3(at.x + 1.5, at.y, at.z), 180)
end
```

## The built-in character screen

The server carries a resource of its own, `character`: XEL's character creator, adapted for
ROME VI. It runs first of all, unless the owner sets
[`set character_creator off`](ref:setting/character_creator) in `server.cfg`.

- A player who joins without a look is held and sees the screen: the face, skin, hair, beard,
  make-up, the body's shape, tattoos and clothes, for a male or female body. Done makes them
  that person and lets their spawn go.
- A player with a look is not held and sees nothing.
- An admin opens the screen for a player with `/character <id>`.
- Its scripts use only the methods on this page, an [in-game function](in-game-functions.md)
  for the stage (the player's own person hidden, the person shown in front of the camera) and
  a [page](pages.md).

To change it, the owner writes it out: `romevi-server export-resource character` puts it in
`resources/character`. A resource of that name, in the resources folder or from the portal,
runs in place of the built-in one. Its code is under the LGPL-3.0-or-later (its `LICENSE.md`
says what that asks of a changed copy you hand on).

Your own game mode needs nothing for it: its spawn waits until the player is done. A resource
that makes players' looks itself (a job's uniform, a game mode with teams) calls
`player:SetLook`; the newest look is the one kept.
