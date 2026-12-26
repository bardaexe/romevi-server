---
title: Unlocks
description: Everything the game locks behind story progress is open on a server; one setting per kind turns the game's own locks back on.
audience: owners
order: 3
section: Configuration
---

# Unlocks

In the story, a player earns weapons, parts, clothes and styles as they play. A server has no
story, so nobody could ever earn them there. ROME VI opens them all from the first minute, for
every player, and gives you one setting per kind to turn the game's own locks back on.

Every setting is on by default, and you can change it in `server.toml` or on the console while
the server runs.

| Setting | What it opens |
| --- | --- |
| [`unlock_weapons`](ref:setting/unlock_weapons) | Every weapon, weapon kit and weapon variant |
| [`unlock_weapon_attachments`](ref:setting/unlock_weapon_attachments) | Optics, muzzles, stocks, barrels, magazines, grips and the other parts fitted to a weapon |
| [`unlock_weapon_skins`](ref:setting/unlock_weapon_skins) | A weapon's looks: decorations, patterns, tints and finishes |
| [`unlock_vehicle_parts`](ref:setting/unlock_vehicle_parts) | Every vehicle part that is not a livery, a wheel or a paint: body kits, bumpers, exhausts, spoilers, engine and other upgrades, lights, interiors |
| [`unlock_vehicle_liveries`](ref:setting/unlock_vehicle_liveries) | Every livery, in both of the layers a vehicle can wear |
| [`unlock_vehicle_wheels`](ref:setting/unlock_vehicle_wheels) | Every rim, wheel and tyre |
| [`unlock_vehicle_paints`](ref:setting/unlock_vehicle_paints) | Every respray, wheel colour and interior colour |
| [`unlock_clothing`](ref:setting/unlock_clothing) | Every garment, shoe, hat, pair of glasses, piece of jewellery, accessory and costume |
| [`unlock_hair`](ref:setting/unlock_hair) | Hair, facial hair and eyebrows, and their colours |
| [`unlock_makeup`](ref:setting/unlock_makeup) | Make-up |
| [`unlock_tattoos`](ref:setting/unlock_tattoos) | Every tattoo |
| [`unlock_radio`](ref:setting/unlock_radio) | The radio station and the songs and shows the story adds later |

```toml
[unlocks]
# Players earn their tattoos and their weapon looks here.
tattoos = false
weapon_skins = false
```

## What off looks like

With a setting off, the game shows that kind as a new game does: most items are open, and the
ones it keeps for later are missing from its lists or marked as locked. The game itself decides
how each list shows a lock.

How much a new game keeps locked differs by kind. In the one game this was measured in, nearly every
weapon was locked, about one weapon look in ten, about one garment in ten, one tattoo in four, and
only a few vehicle parts, liveries and wheels. No paint was locked at all, so
`unlock_vehicle_paints off` changes nothing you can see there.

## Doors

The doors the story keeps locked are open by default too, with a switch of their own that works
the other way round, because it is about the locks: `story_door_locks = true` under `[game]` gives the story's
locks back. A door a resource locks stays locked either way. About one locked door in ten is held
shut by the game in another way and may stay shut. See
[Deaths and doors](server-toml.md#game-systems).

## Off does not mean earned

Nothing in the game opens those items on a server: the story that would do it never runs. If
players should earn them, a resource has to open them, for one player or for a
[routing bucket](../developers/routing-buckets.md):

```lua
-- server.toml has, under [unlocks]: vehicle_liveries = false
Command.Register('liveries', function(admin, args)
    local player = Player.Get(args[1])
    if player then player:SetGameSystem('unlock_vehicle_liveries', true) end
end, { params = { { name = 'id', type = 'integer' } }, restricted = true })
```

The developer guide's [Game systems](../developers/game-systems.md#liveries-a-player-has-to-earn)
has complete examples, also for selling
[single items](../developers/game-systems.md#one-item-for-one-player).

## What the settings do not do

- They open no shop and no place. The kinds of place have
  [settings of their own](server-toml.md#map-and-places), such as `gun_shops` and `mod_shops`.
- They start no mission, activity or street event (`activities` and `world_events` do that part).
- They do not reveal the map (`map_revealed`).
- They give nobody anything. A player still has to buy, find or be given an item.
- They do not touch what your resources do. A weapon or a part a resource hands out was never
  locked.

## What stays locked

| What | Why |
| --- | --- |
| What comes with a paid edition of the game, an early order or a subscription | It is bought, not earned by playing. The game decides it for each player as it always does. |
| The game's features and story steps, such as the bank's savings account, the phone's locked parts, ammunition crafting and the tools for stealing cars | They are not items of these kinds, and some of them would do harm: one freezes the player's bank account. |
| The special ability | Always off on a server: it slows time, which players share. |
| The story's characters, their contacts and messages | They belong to the story, which a server does not run. |

## The radio

A new game has 22 stations on its radio wheel. One more station, and some of the songs and shows of
most stations, come only as the story goes on. With `unlock_radio on` every player has them from
the start. Some shows may talk about things that happen in the story.

The radio is the one unlock that changes something in the player's game: it is opened when the
player is in your world and locked again, exactly as far as it was opened, when the setting is
off or the player leaves. A game on a ROME VI server also refuses to save the story, so this does
not stay with the player. If a player's game cannot refuse that, the radio is left as it is, and
`framework.log` says so. **Not checked in the game yet.**

## Changing a setting while the server runs

`set unlock_clothing off` on the console reaches every game within a moment; nobody has to join
again. A list a player has open may have to be closed and opened once. When a player leaves, their
game has its own locks again. Apart from the radio, nothing in the game is changed for an
unlock, so there is nothing a save could keep.

A player's `framework.log` names the kinds that are open (`unlocks: open: ...`). If it says that
the game build is not known, the settings do nothing in that game until ROME VI is updated for it.

These settings decide what a player's own game offers. A player who changes their game can offer
themselves anything, so a server that sells items must check on its own side what each player
owns.

**Not checked in the game yet:** how each of the game's lists shows an item that is opened this
way, and whether unfinished items the game never shows appear in them.
