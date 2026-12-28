---
title: The character switcher
description: Characters of your own on the key the story uses to switch, each with a portrait the player's game makes of its skin.
audience: developers
order: 33
section: The shared world
---

# The character switcher

In the story, one key switches between its characters. On a server that key shows the characters
**your resources** give the player, with a portrait of each. The story's own two are never there.

```lua
local mayaSkin = { model = 's_f_x_aa_hankswafflesstaff_00' }
local leoSkin = { model = 's_m_x_aa_securityguard_00' }

Player.OnJoining(function(player)
    player.CharacterSwitcher:Add({ id = 'maya', name = 'Maya', line = 'Police', skin = mayaSkin })
    player.CharacterSwitcher:Add({ id = 'leo', name = 'Leo', line = 'Mechanic', skin = leoSkin })
end)

CharacterSwitcher.OnChosen(function(player, id)
    player:SetSkin(id == 'maya' and mayaSkin or leoSkin):Await()
    player.CharacterSwitcher:SetCurrent(id)
end)
```

Each player has a switcher of their own, `player.CharacterSwitcher`. There is nothing to turn on: a
player with no characters has none, and the key does nothing and says nothing. With the first one
you add it is there, and with the last one you take away it closes and is gone.

`examples/resources/[examples]/characters` is a complete small resource with three characters.

## What the player sees

The game's own switch, in the bottom right corner of the screen: two portraits side by side, the
highlighted one with a light frame, and its name and line beside them. With more than two characters
the portraits move along as the player does, and the name says which one it is (`Maya 3/5`).

The player holds the key and lets go to choose: held, it goes on to the next character who is not
locked, and the menu's left and right move it further. Or the player presses it once, moves with the
menu's left and right, and chooses with the menu's accept button. On a pad the key is right on the
D-pad, so pressed again it moves on. The back button closes it, as the key does on the keyboard.

As in the story, the key has to be down for a moment (about a quarter of a second) before the switch
comes up: a quick tap does nothing.

It closes by itself when the player dies, when another of the game's screens or the phone comes up, and
when the last character is taken away.

## A character

[`player.CharacterSwitcher:Add(character)`](ref:method/PlayerCharacterSwitcher:Add) takes:

| Field | What it is |
| --- | --- |
| `id` | Yours: a string or a whole number. You get it back when the player chooses |
| `name` | 1 to 40 bytes |
| `line` | A second line, at most 60 bytes |
| `skin` | Who the portrait shows, as [`player:SetSkin`](ref:method/Player:SetSkin) takes it |
| `picture` | The bytes of a PNG file, shown instead of the portrait |
| `locked` | `true`, or why in at most 60 bytes: it is greyed and cannot be chosen |
| `current` | The character the player is now |

A player has at most eight, every resource's together, in the order you add them. Change one with
[`player.CharacterSwitcher:Change`](ref:method/PlayerCharacterSwitcher:Change), also while the switcher is
open; what you leave out stays, and `false` takes a field off:

```lua
local function setPrison(player, inside)
    player.CharacterSwitcher:Change('leo', { locked = inside and 'In prison until noon' or false })
end
```

A character goes with [`player.CharacterSwitcher:Remove`](ref:method/PlayerCharacterSwitcher:Remove), when
your resource stops, and when the player leaves: add them again when a player joins.

## The portrait

The player's own game makes the portrait, with its own portrait camera, of a person in the skin
you give: face, hair and clothes. It is made once for each skin, a few seconds after you add the
character, and kept while the game runs. Until it is there, and for a character with no skin, an
outline is shown. No picture is sent to your server or to other players.

Give a `picture` when you want your own instead. It is a PNG of at most 160 KB and 512 pixels a
side; a square one is not stretched:

```lua
Player.OnJoining(function(player)
    player.CharacterSwitcher:Add({ id = 'rex', name = 'Rex', picture = Files.Read('rex.png') })
end)
```

## Choosing

[`CharacterSwitcher.OnChosen`](ref:hook/CharacterSwitcher.OnChosen) tells the resource whose
character it is, and **nothing else happens**: you change the skin, the place, the money and the
inventory, whatever a character is on your server. Then mark it with
[`player.CharacterSwitcher:SetCurrent`](ref:method/PlayerCharacterSwitcher:SetCurrent). The server checks
every choice against what it offered: a locked, current or removed character is never told to you.

[`CharacterSwitcher.OnClosed`](ref:hook/CharacterSwitcher.OnClosed) says each time it closed, and
why.

## Choosing before the first spawn

Hold the spawn, put the player's camera above the map, and open the switcher yourself. The game's loading
screen stays up until you end it, and the switcher cannot open behind it:

```lua
Player.OnJoining(function(player)
    player:SetSpawnHold(true)
    player.CharacterSwitcher:Add({ id = 'maya', name = 'Maya' })
    player.CharacterSwitcher:Add({ id = 'leo', name = 'Leo' })
    player.SkyCamera:Rise({ limit = 300 })
    player.LoadingScreen:Hide()
    -- The player's game says it has a switcher as it joins.
    while player:IsConnected() and not player.CharacterSwitcher:Open() do Thread.Wait(500) end
end)

CharacterSwitcher.OnChosen(function(player, id)
    player.CharacterSwitcher:SetCurrent(id)     -- and the skin, money and inventory of yours
    player:SetSpawnHold(false)
end)
```

The camera comes down by itself where the player spawns ([The loading screen and the sky
camera](join-camera.md)). Its `limit` is the longest the player may take.

A player who closes it without choosing is still held: open it again from
`CharacterSwitcher.OnClosed`. Release the hold some other way for a player whose game has no
switcher.

## Games without it

A game older than the switcher shows none, and its key does nothing.
[`player.CharacterSwitcher:IsSupported()`](ref:method/PlayerCharacterSwitcher:IsSupported) is false for
it, and `player.CharacterSwitcher:Open` answers `false, 'unsupported'`. Characters added for such a player
are kept on the server and never sent.
