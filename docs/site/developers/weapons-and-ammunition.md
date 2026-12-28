---
title: Weapons and ammunition
description: Giving players weapons and rounds, how the server holds every player's ammunition, what happens to rounds the game's own world hands out, and vehicles' weapons.
audience: developers
order: 19
section: The shared world
---

# Weapons and ammunition

The server holds every player's ammunition. Your resource gives and takes rounds; the player's game
shows them, reloads and fires at once, and every shot takes one round of what the server holds. A
shot without a round hurts nobody. There is nothing to turn on, and nothing to configure.

None of this has been tried in the game yet.

## Giving a weapon and rounds

```lua
Command.Register('pistol', function(player)
    if not player then return end
    player:GiveWeapon('WEAPONSPEC_PISTOL_SERVICE_DEFAULT', { ammo = 60 })
end)
```

| Method | What it does |
| --- | --- |
| [`player:GiveWeapon(weapon, { ammo = n })`](ref:method/Player:GiveWeapon) | The weapon, with `n` rounds more of what it takes. Without `ammo` the player keeps what the game itself gives the weapon with. |
| [`player:GiveAmmo(weapon, rounds)`](ref:method/Player:GiveAmmo) | Rounds of what the weapon takes. |
| [`player:RemoveAmmo(weapon, rounds)`](ref:method/Player:RemoveAmmo) | Takes them, no more than the player has. |
| [`player:SetAmmo(weapon, rounds)`](ref:method/Player:SetAmmo) | Sets how many they have. |
| [`player:GetAmmo(weapon)`](ref:method/Player:GetAmmo) | How many they have, the clip's with the rest. |
| [`player:GetAllAmmo()`](ref:method/Player:GetAllAmmo) | Every kind they have, by its hash. |

- Rounds belong to the **kind of ammunition**, not to the weapon. Two weapons that take the same
  kind share them. The [ammunition](/catalog/ammo) of the game catalog lists every kind, with its
  hash, the weapons that take it and what it fires.
- The most of one kind is 9999.
- Rounds stay through a death, a spawn and a change of routing bucket. A player with a portal
  account has them again when they come back to this server; each server keeps its own. If your game
  mode starts everyone afresh, set them when a player spawns.
- A player starts a session with what the server holds and nothing else: ammunition from the story
  or from another server does not come along.

Use these methods, not the game's natives, to change ammunition. What a native sets is put back to
what the server holds.

## The weapon in hand

[`player:GetHeldWeapon()`](ref:method/Player:GetHeldWeapon) is the weapon in the player's hand, as
their game last said it: its 32-bit hash, or nil before the first word since their spawn, when the
game said none, while they spectate, and once they left. The game's own value for bare hands
comes back as it is. [`Player.OnHeldWeaponChanged`](ref:hook/Player.OnHeldWeaponChanged) hears
each change, with the weapon before:

```lua
Player.OnHeldWeaponChanged(function(player, weapon, previous)
    Nui.Send(player, { action = 'held', weapon = weapon, previous = previous })
end)
```

- It is the player's game's word, as a shot's weapon is. The weapon the server gave is
  [`player:GetWeapon()`](ref:method/Player:GetWeapon).
- The first word after a spawn is where it starts, and is not told. A player whose connection
  dropped and who took their seat back keeps it.
- A game that changes weapons faster than 4 times a second is not told change by change: the
  newest is told once there is room again.
- To put a weapon in their hand, call the game's native in their game yourself:
  `player.Native.Weapon.SET_CURRENT_PED_WEAPON(...)`.

## A shop, a crate, a pickup of your own

Give the rounds where you take the money:

```lua
local price = 50

Command.Register('buyammo', function(player)
    if not player then return end
    if player:RemoveCash(price) then
        player:GiveAmmo('WEAPONSPEC_PISTOL_SERVICE_DEFAULT', 24)
    end
end)
```

A pickup is the same: give them in [`Pickup.OnCollected`](ref:hook/Pickup.OnCollected).

## What the game's own world hands out

A shared ped who falls leaves a few rounds of what their weapon takes, once, for a player who walks
up; the player keeps them. Anything else the game's own world gives (its shops, its crates) is put
to your resources with [`Player.OnAmmoChanging`](ref:hook/Player.OnAmmoChanging), and is taken back
unless a handler returns `true`:

```lua
Player.OnAmmoChanging(function(player, change)
    return change.new - change.old <= 50
end)
```

[`Player.OnAmmoChanged`](ref:hook/Player.OnAmmoChanged) hears every change that is not a shot, with
the rounds before and after and the cause: `'script'` or `'gain'`.

## Vehicles' weapons

A weapon of a vehicle has no end of rounds until your resource sets a number with
[`vehicle:SetWeaponAmmo(weapon, rounds)`](ref:method/Vehicle:SetWeaponAmmo). The server then counts
the shots down, whoever fires, and with none left the weapon hurts nobody. This version of the game
gives the server no way to set the number the game itself shows, so it may still be seen firing.
[`vehicle:GetWeaponAmmo(weapon)`](ref:method/Vehicle:GetWeaponAmmo) reads what is left.

## Which weapons count

[`Fight.SetWeaponAllowed`](ref:function/Fight.SetWeaponAllowed),
[`Fight.SetWeaponFireRate`](ref:function/Fight.SetWeaponFireRate) and
[`Fight.SetWeaponRange`](ref:function/Fight.SetWeaponRange) say which weapons hurt, how fast and how
far; see [Fights and damage](fights.md#your-rules).
