---
title: Game systems per player and bucket
description: Turn the phone, the wheels, the law, the game's prompts, the place icons and the other parts of the game on or off for one player or one routing bucket from a resource.
audience: developers
order: 31
section: The shared world
---

# Game systems per player and bucket

The server's owner turns parts of the game on or off for everyone in `server.toml`: the phone, the
weapon wheel, the police, the game's own prompts, the cash machines' icons and the rest (see
[server.toml](../owners/server-toml.md#game-systems)). A resource can change any of them for one
player, or for everyone in one [routing bucket](routing-buckets.md):

| Method | Returns | What it does |
| --- | --- | --- |
| [`player:SetGameSystem(name, enabled?)`](ref:method/Player:SetGameSystem) | `boolean, reason?` | Turns one game system or kind of place on (`true`) or off (`false`) in this player's game only. `nil` takes your resource's rule back. `false, 'gone'` once they left. |
| [`player:IsGameSystemEnabled(name)`](ref:method/Player:IsGameSystemEnabled) | `boolean` | What their game is told now. |
| [`player:GetGameSystems()`](ref:method/Player:GetGameSystems) | `table` | Every name with what their game is told, such as `{ phone = true, atms = false, ... }`. |
| [`bucket:SetGameSystem(name, enabled?)`](ref:method/Bucket:SetGameSystem) | `boolean` | The same for every game in the bucket, now and whoever comes in later. |
| [`bucket:IsGameSystemEnabled(name)`](ref:method/Bucket:IsGameSystemEnabled) | `boolean` | What a game in the bucket is told when its player has no rule of their own. |
| [`bucket:GetGameSystems()`](ref:method/Bucket:GetGameSystems) | `table` | Every name, as above. |

`name` is the setting's name on the console; its reference page shows the key the owner writes in
`server.toml` (`phone` is `enabled` under `[phone]`).

## Who wins

Each call sets a rule of your resource's. What a player's game is told is decided in this order,
the first that has a rule for the name:

1. a rule for the player (`player:SetGameSystem`);
2. a rule for the bucket they are in (`bucket:SetGameSystem`);
3. the owner's setting in `server.toml`.

When two resources set the same name for the same player (or the same bucket), the later call
wins. When the winner takes its rule back with `nil`, or stops, the other's rule counts again;
when none is left, the bucket's or the owner's does. So a resource never has to remember what was
there before it: it sets what it needs and takes it back when it is done, and so does every other
resource.

## A lobby without the phone and the wheels

Players who have just joined wait in a lobby until they pick a team. They should not take out a
phone or a weapon there.

```lua
local LOBBY_OFF = { 'phone', 'weapon_wheel', 'emote_wheel' }

Player.OnJoining(function(player)
    for _, name in ipairs(LOBBY_OFF) do
        player:SetGameSystem(name, false)
    end
end)

Command.Register('play', function(player)
    if not player then return end
    for _, name in ipairs(LOBBY_OFF) do
        -- This resource's rule taken back: the owner's setting, unless another rule holds.
        player:SetGameSystem(name, nil)
    end
    player:Spawn(Vector3(-990.0, -2700.0, 20.0), 90.0)
end)
```

## A match without the phone

A match runs in its own bucket. Nobody in it should take out a phone or call a car of the game's
own, whoever joins the match later.

```lua
local MATCH = Bucket.Get(100)
MATCH:SetGameSystem('phone', false)
MATCH:SetGameSystem('personal_vehicles', false)
MATCH:SetGameSystem('vehicle_call_prompt', false)

Command.Register('join', function(player)
    if not player then return end
    player:SetBucket(MATCH)
end)
```

When this resource stops, the match's rules go with it. A bucket's rules also go when it closes
(by `bucket:Close()`, or on its own once nobody has been in it for a while: see
[Closing](routing-buckets.md#closing)).

## A job that hides the cash machines from one player

A courier on duty should see their delivery points, not every cash machine on the map.

```lua
local onDuty = {}

Command.Register('duty', function(player)
    if not player then return end
    onDuty[player] = not onDuty[player]
    player:SetGameSystem('atms', not onDuty[player])
    print(player.Name, onDuty[player] and 'is on duty' or 'is off duty')
end)

Player.OnLeft(function(player)
    onDuty[player] = nil
end)
```

## The names

### Game systems

All are on by default but `police`, `robberies`, `combat_roll`, `aim_assist` and `reduced_vehicle_damage`. A
star (*) marks what has not been checked in the game yet.

**Phone and menus**

| Name | Off means |
| --- | --- |
| `phone` | The phone key is disabled: no phone. One already in hand stays until it is put away |
| `phone_camera` | The phone's camera key is disabled |
| `weapon_wheel` | The key that opens the weapon wheel is disabled |
| `emote_wheel` | The key that opens the emote wheel is disabled |

**HUD and map**

| Name | Off means |
| --- | --- |
| `game_hud` | The game's own HUD leaves the screen whole. On again: it comes back as it was |
| `minimap` | The game's minimap leaves the screen whole. On again: it comes back as it was |
| `minimap_auto_hide` | The minimap stays on when the player stands still. On: as the player chose in the game's settings |
| `health_hud` | The health bar leaves the HUD. Health itself works as before |
| `money_hud` | The cash and the bank leave the HUD. Always off while the server keeps no money |

**Player**

| Name | Off means |
| --- | --- |
| `stamina` | Stamina never runs out; its bar leaves the HUD. Only resources change it: the owner has no setting for it |
| `talking_faces` | This player's game moves no mouths while players talk on voice * |

**Death and respawn**

| Name | Off means |
| --- | --- |
| `death_system` | No death screen and no respawn by itself: your resource does both |
| `death_filter` | Without the grey look of the death screen. Counts only with `death_system` on |
| `wasted_screen` | No Wasted text and no red screen while the player is dead * |

**Police and crime**

| Name | Off means |
| --- | --- |
| `police` | Off by default: no wanted level. On: this player's game runs its own police |
| `police_incidents` | The game is told to start none of its own police incidents, investigations or police that appear on their own |
| `arrest_release` | An arrested player stays arrested until a resource lets them go. On: 5 seconds |
| `robberies` | The game's own robberies. Not yet active |

**Vehicles**

| Name | Off means |
| --- | --- |
| `personal_vehicles` | The game's own personal vehicles are held back * |
| `rentals` | The game's scooter rentals stay held: their icons leave the map |
| `reduced_vehicle_damage` | Off by default: the game's normal vehicle damage. On: the vehicle this player drives takes less * |
| `vehicle_repair_service` | The Repair row of the game's gas stations is not offered to this player, and no repair they buy there counts ([Repair at the game's gas stations](vehicles.md#repair-at-the-games-gas-stations)). Needs the `gas_stations` place type too. Not yet active |

**Weapons and combat**

| Name | Off means |
| --- | --- |
| `combat_roll` | No combat roll (off by default). On: Jump while aiming rolls the player along the way they move, their aim kept |
| `aim_assist` | Off by default: the game does not help this player aim (no lock, no slower stick near a target, no bent shots). On: help as the owner's [`aim_assist_preset`](ref:setting/aim_assist_preset) and [`aim_assist_strength`](ref:setting/aim_assist_strength) say (the lock and the bent shots *) |
| `weapon_drops` | Nobody leaves a weapon behind when they die or are knocked out * |

**Loot and shops**

| Name | Off means |
| --- | --- |
| `world_loot` | The items the game lays out in its world are hidden, and its safes and cash registers are empty * |
| `gun_shop_loot` | Nothing to take in gun shops. Follows `world_loot` until somebody sets it * |
| `jewelry_store_loot` | Nothing to take in jewelry stores. Follows `world_loot` likewise * |
| `shop_loot` | Nothing to take in every other shop. Follows `world_loot` likewise * |
| `register_loot` | Cash registers are empty. Follows `world_loot` likewise * |
| `safe_loot` | Safes, lockboxes and locked cash drawers are empty. Follows `world_loot` likewise * |
| `body_loot` | This player's game offers no search of people who are dead or knocked out * |
| `trunk_loot` | The items the game stocks in cars' trunks are taken away |

**World and activities**

| Name | Off means |
| --- | --- |
| `collectibles` | The collectibles' icons leave the map |
| `photo_ops` | The photo ops' icons leave the map |
| `stunt_jumps` | Stunt jumps do not trigger; their icons leave the map |
| `world_events_crimes`, `world_events_encounters`, `world_events_police` | The game's own street events of that kind do not start in this player's game. Not yet active: no street event starts on a server yet |
| `world_events_ambient` | The reckless drivers, street crimes and chases of the game's own street population. Not yet active: the game has them whatever this says |

What some of them need more words for:

- **`death_system`.** The game's HUD is not drawn while the player is dead. On: the game's own death
  screen, then the server brings them back. `death_filter` and `wasted_screen` count only with it on.
  See [Respawning after a death](fights.md#respawning-after-a-death).
- **`wasted_screen`.** While they are dead the whole HUD is not drawn (the minimap, the wheels, the
  pause menu); everything is back the moment they live again. The death sound and the camera stay.
- **`police`.** No other player sees that police. For a jail after an arrest, turn `arrest_release`
  off: see [A jail after an arrest](#a-jail-after-an-arrest).
- **`money_hud`.** `player:IsGameSystemEnabled('money_hud')` reads false while the server keeps no money
  (`money.enabled = false`), whatever was set.
- **`personal_vehicles`.** Your own [personal vehicles](personal-vehicles.md) work either way.
- **`reduced_vehicle_damage`.** The player's own choice in the game's settings has no effect either way.
- **`aim_assist`.** You turn it on or off, for a player or a routing bucket: help in a co-op bucket, for
  example, and none in the fights. The preset and the strength are the owner's, the same for everyone. While
  the server decides the preset, or the help is off, a script that calls `SET_PLAYER_TARGETING_MODE` itself is
  overruled within a second. A player whose ROME VI is from before this system keeps their own help.
- **`talking_faces`.** The other games still move this player's mouth by their own setting.
- **Loot.** Food, drink, phones and notes stay with `world_loot` off, and turning it on brings
  everything back. With it off and `jewelry_store_loot` on for a player, they can empty a jeweler's
  cases and find nothing elsewhere. What you create, give, place or drop yourself is never touched.
- **`weapon_drops`.** Holstered weapons stay too, and none is shot out of a hand. Weapons already on
  the ground stay.
- **`body_loot`.** Bodies already lying there close within a moment.
- **`trunk_loot`.** A car emptied stays empty when it is turned on again.

### Unlocks

What the game locks behind the story's progress. All are on by default, so everything
of the kind is open; off, the game's own locks count.

| Name | Off means |
| --- | --- |
| `unlock_weapons` | Only the weapons a new game leaves open are open. |
| `unlock_weapon_attachments` | Only the weapon parts a new game leaves open are open. |
| `unlock_weapon_skins` | Only the weapon looks a new game leaves open are open. |
| `unlock_vehicle_parts` | Only the vehicle parts a new game leaves open are open. |
| `unlock_vehicle_liveries` | Only the liveries a new game leaves open are open. |
| `unlock_vehicle_wheels` | Only the wheels a new game leaves open are open. |
| `unlock_vehicle_paints` | Only the paints a new game leaves open are open. |
| `unlock_clothing` | Only the clothes a new game leaves open are open. |
| `unlock_hair` | Only the hair styles a new game leaves open are open. |
| `unlock_makeup` | Only the make-up a new game leaves open are open. |
| `unlock_tattoos` | Only the tattoos a new game leaves open are open. |
| `unlock_radio` | The radio plays what a new game has: the station and the songs and shows the story adds later are locked again. |

### Prompts

Each turns off the game's own prompt for one of its player actions, and
the action behind it. All are on by default, and a prompt nobody turns off is never touched.

| Name | The game's prompt for |
| --- | --- |
| `vehicle_call_prompt` | Calling, finding and towing a personal vehicle |
| `trunk_prompt` | A trunk's loadout, its long guns and its storage; stowing, removing and clearing |
| `rob_prompt` | Robbing someone |
| `loot_prompt` | Looting |
| `pickup_prompt` | Picking things up |
| `seat_rest_prompt` | Resting on a bench or a seat |
| `order_food_prompt` | Ordering food |
| `tip_prompt` | Tipping |
| `lift_prompt` | Lifting someone |
| `hold_hands_prompt` | Holding hands |
| `restrain_prompt` | Restraining someone |
| `talk_prompt` | Talking to someone |
| `hail_prompt` | Hailing someone |
| `pick_lock_prompt` | Picking a lock |
| `clone_key_prompt` | Cloning a key |
| `revive_prompt` | Reviving someone |
| `surrender_prompt` | Surrendering |
| `hand_over_weapon_prompt` | Handing a weapon over |
| `photo_studio_prompt` | The photo studio |
| `security_system_prompt` | A security system |

The prompts are **not checked in the game yet**: which value of the game's switch turns a prompt
off is not known for certain. If a prompt still shows while it is off, or stays away once it is
on again, the game's switch is the other way round, and a later build fixes it. A player's game
writes `systems: trunk_prompt off` and the like to its log (`framework.log`).

### Kinds of place

`gun_shops`, `clothing_shops`, `barbers`, `tattoo_shops`, `pawn_shops`,
`jewelry_stores`, `convenience_stores`, `liquor_stores`, `restaurants`, `bars`, `mod_shops`,
`pay_and_spray`, `car_washes`, `gas_stations`, `clubs`, `banks`, `atms`, `safehouses`, `garages`,
`real_estate`. Off takes their icons off this player's map where the game can do so (cash
machines, property, and the shops once every shop type is off: the game has one map category for
all its shops). The places themselves open in a later update.

The map's switch (`map_revealed`), `activities` and `world_events` are the owner's alone: they
are not names a resource can set for one player. The kinds of street event
(`world_events_crimes` and the others) are names it can set.

Some parts of the game are the same on every server and are no game system at all, so no
resource can turn them on or off: the story's own characters are never there to switch to (the
switch's key shows [the characters a resource adds](character-switcher.md), and nothing without
any), the game's "Explore Leonida" map entry is always removed, other players' bodies always show as their
own games drew them, with the clips each body plays, and the game draws no names over players'
heads. `player:SetGameSystem('character_wheel', true)` raises the same error as any other name
that is no game system.

A name that is neither a game system nor a kind of place is a mistake in the script: the call
raises an error that names the closest one (`'phnoe' is no game system or place type (did you
mean 'phone'?)`).

## Liveries a player has to earn

On a server where upgrades are earned, the owner writes `vehicle_liveries = false` under
`[unlocks]` in `server.toml`. A resource then opens the kind for each player who has earned it:

```lua
Command.Register('licence', function(player)
    if not player then return end
    player:SetGameSystem('unlock_vehicle_liveries', true)
end)
```

The other way round works too: with the owner's setting on, a bucket for a race of standard cars
turns the parts off for whoever is in it.

```lua
local STOCK_RACE = Bucket.Get(200)
STOCK_RACE:SetGameSystem('unlock_vehicle_parts', false)
STOCK_RACE:SetGameSystem('unlock_vehicle_wheels', false)
```

An unlock decides what the game's own lists offer that player. It does not take off a part a
vehicle already has, and it does not stop your own scripts: what a resource gives with
`vehicle:SetParts` or `player:GiveWeapon` was never locked. The rule lasts as long as the
player is here and your resource runs, so set it again when they join. To ask what a player's
game thinks of one item, call the game's own native:
`player.Native.Await.Unlock.UNLOCK_IS_UNLOCKED(item, 0)`, with the item's name hash (a vehicle
part's is its shop item's, `vehiclemod_...`).

## A jail after an arrest

A player who is arrested, by the game's own police or by a ped you gave `TASK_ARREST_PED`, is let go
after 5 seconds. A resource that has a jail turns that off and does the rest itself:

```lua
local CELL = Vector3(-990.0, -2700.0, 20.0)

-- For everyone in the main world. The rule ends when your resource stops.
Bucket.Get(0):SetGameSystem('arrest_release', false)

Player.OnJoining(function(player)
    while player:IsConnected() do
        Thread.Wait(1000)
        if player:IsSpawned() and player.Native.Await.Player.IS_PLAYER_BEING_ARRESTED(player, false) then
            Thread.Wait(4000) -- the game's "Busted" screen
            player.Native.Player.RESET_PLAYER_ARREST_STATE(player)
            player.Native.Task.UNCUFF_PED(player)
            player:SetPosition(CELL)
        end
    end
end)
```

`RESET_PLAYER_ARREST_STATE` ends the arrest. The cuffs are a thing of their own: leave `UNCUFF_PED`
out and the player goes to the cell in cuffs.

To keep them cuffed in the cell, through deaths and reconnects, call
[`player:SetCuffed(true)`](ref:method/Player:SetCuffed) instead of leaving the arrest's cuffs on,
and `player:SetCuffed(false)` when they are let out. Cuffs a resource keeps this way stay on also
while `arrest_release` is on: the release takes off only the cuffs the arrest put on.
## One item for one player

A server that sells single items opens them one by one with
[`player:SetUnlock(item, unlocked)`](ref:method/Player:SetUnlock). A rule for an item counts
before the setting of its kind, in both directions:

| Rule | What the player's game shows |
| --- | --- |
| `player:SetUnlock(item, true)` | Unlocked, also when the owner turned the kind off. |
| `player:SetUnlock(item, false)` | The game's own lock, also while the kind is on. |
| `player:SetUnlock(item, nil)` | Your resource's rule is gone: the kind's setting counts. |

A shop for liveries, on a server with `vehicle_liveries = false` under `[unlocks]`, that remembers
what each player bought:

```lua
local PRICE = 5000
local FOR_SALE = {
    stripes = 'vehiclemod_akane_livery_lyr2_dualstripes1',
    trim = 'vehiclemod_akane_livery_lyr2_dualtrimstripes1',
}
local bought = {}   -- player -> { stripes = true, ... }; keep it in your own storage too

local function open(player)
    for name in pairs(bought[player] or {}) do
        player:SetUnlock(FOR_SALE[name], true)
    end
end

Player.OnJoining(open)

Command.Register('buylivery', function(player, args)
    local name = args[1]
    if not player or not FOR_SALE[name] then return end
    if not player:RemoveCash(PRICE) then return end
    bought[player] = bought[player] or {}
    bought[player][name] = true
    open(player)
end)

Player.OnLeft(function(player)
    bought[player] = nil
end)
```

- `item` is the item's name or its hash. A vehicle part is named by its shop item, which starts
  with `vehiclemod_`.
- `false, 'unknown-item'`: the name is none the game locks, or it is a feature of the game, a
  story step or part of a paid edition, which a resource cannot open.
- One player can have 4,096 items with a rule. After that the call gives `false, 'limit'`.
- Rules last as the ones for game systems do: until the player leaves or your resource stops.
- [`player:IsUnlocked(item)`](ref:method/Player:IsUnlocked) says what the server tells their game,
  and [`player:GetUnlocks()`](ref:method/Player:GetUnlocks) lists the rules.

A player with a changed game can show themselves any item. Before your script puts a livery on a
vehicle, look in your own list of what they bought.

## A roll for one team

`combat_roll` is off unless the owner turns it on. A resource can give the roll to some players
alone, such as the players of a shooting match:

```lua
Command.Register('match', function(player)
    if not player then return end
    player:SetGameSystem('combat_roll', true)
end)

Command.Register('leave', function(player)
    if not player then return end
    -- Back to what the server's owner set.
    player:SetGameSystem('combat_roll', nil)
end)
```

With it on, Jump while aiming rolls the player along the way they move (or face, when they stand)
for about a second, their aim kept. The game does it all: the server stores nothing of a roll and
sends no hook for it. It needs the body poses on (the owner's `body_poses`, on by default).

## What "not yet active" means

`robberies` and most kinds of place are read and sent to the player's game, but the
game cannot act on them yet. `player:SetGameSystem('robberies', true)` is accepted, and
`IsGameSystemEnabled` reads it back, but nothing changes in the game until that part can run on a
server. A script written now keeps working when it does.

## How long a setting lasts

- A rule for a player lasts while they are on the server, also when their game reconnects, and
  goes when they leave. A player who moves to another bucket keeps their own rules and is told
  the new bucket's.
- A rule for a bucket lasts until the bucket closes. Setting one opens the bucket, as its other
  settings do.
- Every rule is your resource's: `nil` takes it back, and all of them go when your resource stops
  (or restarts). Another resource's rules stay.
- The player's game is told at once; it carries the change out within a second or so.
- For everyone at once, loop over [`Player.All()`](ref:function/Player.All) and set it in
  [`Player.OnJoining`](ref:hook/Player.OnJoining) for those who come later, or ask the owner to
  change `server.toml`. [`Server.GetSetting('phone')`](ref:function/Server.GetSetting) reads the
  owner's own setting.
