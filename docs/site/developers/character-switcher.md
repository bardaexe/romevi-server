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

The game's own switch, in the bottom right corner of the screen: the portraits side by side, the
highlighted one with a light frame. There is nothing else but the game's help box at the top left, which names the buttons, unless you
[turn it on](#what-it-shows). A player may have as many characters as you like. Every one is shown that
the screen has room for (about sixteen on a usual one), and with more the row moves along as the player does.

It works with the story's own two buttons. The player **holds** the key that shows the switch,
**presses** the button that switches, once for each character further, and lets go of the key to choose. Let go without a
move, it only closes. Or the player lets go of the key as soon as the switcher is there: then it stays, the same button
moves on, the menu's accept button chooses, and the back button or the key closes it.

| What | The game's action | On a pad | On a keyboard, as VODKA sets it |
| --- | --- | --- | --- |
| Show the switcher | `INPUT_SHOW_SWITCH_CHARACTER` | Right on the D-pad | E or the right arrow |
| Next character | `INPUT_SWITCH_CHARACTER` | RB (R1) | Q |
| The one before | the other shoulder button | LB (L1) | Tab |

These are the game's actions, so whoever set other keys or buttons for them uses those here too, and the help box
shows them. The key that shows the switcher never moves the highlight.

As in the story, the key has to be down for a moment (about a quarter of a second) before the switch
comes up: a quick tap does nothing.

The world goes on while it is open. The story slows the time then; on a server nothing does, neither for the
player nor for the others.

It closes by itself when the player dies, when another of the game's screens or the phone comes up, and
when the last character is taken away.

## A character

[`player.CharacterSwitcher:Add(character)`](ref:method/PlayerCharacterSwitcher:Add) takes:

| Field | What it is |
| --- | --- |
| `id` | Yours: a string or a whole number. You get it back when the player chooses |
| `name` | 1 to 40 bytes. Shown when the option `name` is on |
| `line` | At most 60 bytes. Shown under the name when the option `line` is on |
| `skin` | Who the portrait shows, as [`player:SetSkin`](ref:method/Player:SetSkin) takes it |
| `picture` | The bytes of a PNG file, shown instead of the portrait |
| `locked` | `true`, or why in at most 60 bytes (shown in place of the line): it is greyed and cannot be chosen |
| `current` | The character the player is now |

There is no limit on how many you add, and they stand in the order you add them. (A player's game takes
at most 512 pictures of yours; portraits need none.) Change one with
[`player.CharacterSwitcher:Change`](ref:method/PlayerCharacterSwitcher:Change), also while the switcher is
open; what you leave out stays, and `false` takes a field off:

```lua
local function setPrison(player, inside)
    player.CharacterSwitcher:Change('leo', { locked = inside and 'In prison until noon' or false })
end
```

A character goes with [`player.CharacterSwitcher:Remove`](ref:method/PlayerCharacterSwitcher:Remove), when
your resource stops, and when the player leaves: add them again when a player joins.

## What it shows

[`player.CharacterSwitcher:SetOptions`](ref:method/PlayerCharacterSwitcher:SetOptions) turns on what the
game's own switch does not have, and says how many portraits there are at once:

| Option | What it does | At first |
| --- | --- | --- |
| `name` | The highlighted character's name stands left of the portraits | off |
| `line` | Their line stands under it, or why they are locked | off |
| `counter` | It says which one of how many it is (`3/5`) | off |
| `slots` | The most portraits at once, from 1; `false` for as many as there is room for | `false` |

```lua
Player.OnSpawned(function(player)
    player.CharacterSwitcher:SetOptions({ name = true, line = true, slots = 3 })
end)
```

What you leave out stays, and a change is seen at once, also while the switcher is open. With more
characters than `slots` the row moves along with the highlight. With fewer it is shorter: like the game's
own, it has no empty places. The options are the player's, so with several resources the last word counts;
they are as at first again when the resource that set them stops.

## The portrait

The player's own game makes the portrait, with its own portrait camera, of a person in the skin you
give: face, hair and clothes. It is made once for each skin and then kept on the player's PC, for
your server alone: at the next start of the game it is there at once. Making one takes about four
seconds, many in a row about three each, those nearest to the highlighted character first. Right
after the game has started the first ones can take ten seconds or more. Until it is there, and for a
character with no skin, an outline is shown. No picture is sent to your server or to other players.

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

The player's phone shows the portrait of the character they are now by itself, at the top of Settings and
Fitness. The name there is the player's until you give it the character's with
[`player.Phone:SetOwner`](ref:method/PlayerPhone:SetOwner), each time they switch:

```lua
local NAMES = { maya = 'Maya', leo = 'Leo' }

CharacterSwitcher.OnChosen(function(player, id)
    player.Phone:SetOwner({ name = NAMES[id] })
end)
```

[`CharacterSwitcher.OnClosed`](ref:hook/CharacterSwitcher.OnClosed) says each time it closed, and
why.

A script opens it with [`player.CharacterSwitcher:Open`](ref:method/PlayerCharacterSwitcher:Open), closes it
with [`player.CharacterSwitcher:Close`](ref:method/PlayerCharacterSwitcher:Close), and moves the highlight with
[`player.CharacterSwitcher:Select`](ref:method/PlayerCharacterSwitcher:Select). The choice is always the player's.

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

Where they spawn is up to the resource that spawns players. The `spawnmanager` of a new server waits until the
hold is gone, then puts them into the world and leaves their skin alone. When your own resource spawns
them, call [`player:Spawn`](ref:method/Player:Spawn) before you let go.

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
