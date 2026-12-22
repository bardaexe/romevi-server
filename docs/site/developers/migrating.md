---
title: Moving to protocol 47
description: What changed for resource authors when scripts became Pluto (protocol 47), and what changed in protocols 19 to 26 for authors and for tools that read the reference.
audience: developers
order: 26
section: Moving over
---

# Moving to protocol 47

This build of ROME VI speaks protocol 47. Scripts and in-game functions run on **Pluto 0.14**, a
superset of Lua 5.5; before, they ran on Lua 5.4.

## Moving to protocol 47: Pluto

**Most resources need no change.** Start yours and read the console: a line that starts with
`warning:` names the script, the line and what to look at. No class, method, hook or setting of the
API is renamed by this move. Players need a game build of protocol 47.

What you may use now is in [The language: Pluto](pluto.md).

### File names

New resources use `manifest.pluto` and scripts that end in `.pluto`. **Renaming a resource you have is
optional:** `manifest.lua` and `.lua` scripts are read exactly the same and stay supported, and one
resource may have both kinds of script. If you do rename:

1. Rename the manifest and the scripts, and change the names in `scripts` and `maps`.
2. Do not leave the old file beside the new one. A folder with both manifests does not start, nor
   does a resource that lists `lib/util.pluto` and `lib/util.lua`; the console says which.
3. `require('lib.util')` needs no change: it finds `lib/util.pluto`, then `lib/util.lua`. A
   `require` that names the extension does.

The in-game functions of a renamed script are sent to players once more. On GitHub, add
`*.pluto linguist-language=Lua` to the repository's `.gitattributes` to keep the colours.

### What changed from Lua 5.4 to 5.5

| What | Before | Now |
| --- | --- | --- |
| A number with a fraction, as text | `tostring(0.1 + 0.2)` is `0.3` | `0.30000000000000004`: every digit needed to read it back. The same for `print`, `..` and keys made from numbers. `0.1` and `3.0` print as before. Write `string.format('%.2f', x)` |
| The length of a list with a nil inside | `#{ 1, nil, 3 }` is 3 | 1: it stops at the first gap, and so does `table.unpack(t)`. Use `table.pack(...)` and its `n`, `select('#', ...)` and `table.unpack(t, 1, n)` |
| A list with a gap given to the API | What followed the gap could be lost | An error: `a list has no gaps` |
| A `for` loop's own variable | `for i = 1, 3 do i = i + 1 end` ran | Does not compile. Use a second variable: `local following = i + 1` |
| `error(nil)` under `pcall` | Gives nil | Gives the text `<no error object>` |
| Chains of `__call` metamethods | No such limit | At most 15 deep |
| `utf8.offset` | One value | Two: where the character starts and ends |
| `_VERSION` | `Lua 5.4` | `Lua 5.5`; `_PVERSION` is `Pluto 0.14.0` |
| `global x` | A mistake | Declares a global. `global` as a name still works |

A list that may have gaps, before and after:

```lua before
local function report(...)
    local values = { ... }
    for i = 1, #values do print(values[i]) end
end
```

```lua
local function report(...)
    local values = table.pack(...)
    for i = 1, values.n do print(values[i]) end
end

report('red', nil, 'blue')
```

A number in a text, before and after:

```lua before
print('Distance: ' .. distance)
```

```lua
local distance = Vector3(0.0, 0.0, 0.0):Distance(Vector3(1.0, 2.0, 3.0))
print(string.format('Distance: %.1f', distance))
```

### What Pluto changes

| What | Before | Now |
| --- | --- | --- |
| `switch`, `continue`, `enum`, `new`, `class`, `parent`, `export` as names | Plain names | Keywords. See [below](#my-resource-uses-one-of-the-seven-words-as-a-name) |
| `case`, `default`, `as`, `begin`, `extends`, `instanceof` as names | Plain names | Still plain names; they mean something only inside the syntax they belong to |
| `!=`, `a += 1`, `a ?? b`, `a?.b`, `c ? a : b`, `$"..."`, short functions with `->` | Mistakes | Pluto's syntax. Nothing that was valid changes its meaning |
| `'a' .. true` | An error | `atrue` |
| `text[1]`, `text[-1]` on a string | nil | A character |
| `string.split`, `table.contains`, `math.round` and others | Not there | There ([Library additions](pluto.md#library-additions)). If your resource puts its own function under such a name, yours is used |
| `os` | `time`, `clock`, `date`, `difftime` | Also `seconds`, `millis`, `micros`, `nanos` and `unixseconds` |
| `warn('...')` | Did nothing you could see | Prints a `warning:` line on the console |

### My resource uses one of the seven words as a name

A script that declares the name itself runs, with a warning. One that reads such a global from
another file does not compile:

```text
server.lua line 2: this is not valid Pluto: function arguments expected near '<eof>'. 'new' is a keyword of Pluto: rename it, or put compatible_mode 'on' in the manifest to write this resource as plain Lua
```

As a field (`t.new`, `{ class = 1 }`, `shop:new()`) or a `goto` label, a word needs nothing. For the
rest there are three ways out:

1. **Say so in the manifest.** The seven words are then plain names in every script and in-game
   function of the resource:

   ```lua
   compatible_mode 'on'
   script 'server.lua'
   ```

2. **Rename the variable.** Best for a resource you go on working on.
3. **Turn them off in one file**, with `pluto_use * = false` as its first statement. In-game functions
   do not follow it: they follow the manifest only.

### I matched on error text

Most messages are as they were. These differ:

| When | Before | Now |
| --- | --- | --- |
| A script does not compile | `this is not valid Lua: ...` | `this is not valid Pluto: ...` |
| `'x' + 1` | Lua 5.4's text | `attempt to add a 'string' with a 'number'` |
| Assigning to a loop's variable | Ran | `attempt to assign to const variable 'i'` |
| Out of instructions | `(100,000 Lua instructions)` | `(100,000 instructions)` |
| Out of memory | `keep less in Lua tables` | `keep less in tables` |
| A missing manifest | `has no manifest.lua` | `has no manifest.pluto (or manifest.lua)` |

## Moving from protocol 18 to 26

The rest of this page is for resources written before protocol 26. **Manifests do not change, and
scripts change only if they use safe zones, a player's look or a vehicle's look** (see
[Safe zones are gone](#safe-zones-are-gone), [Looks are now skins](#looks-are-now-skins) and
[A vehicle's look is now its parts](#a-vehicles-look-is-now-its-parts)).

## What protocol 26 adds

The main world's weather and time, when the server's owner allows it. With
[`set resources_set_weather_time on`](ref:setting/resources_set_weather_time) in `server.cfg`,
`Bucket.Get(0)` takes [`SetWeather`](ref:method/Bucket:SetWeather),
[`SetTime`](ref:method/Bucket:SetTime), [`SetTimeFrozen`](ref:method/Bucket:SetTimeFrozen) and
the new [`SetTimeSpeed`](ref:method/Bucket:SetTimeSpeed) as every other bucket does. Every bucket
also tells how fast its clock runs and whether it stands still. Nothing renamed.

| Where | What changed | What you do |
| --- | --- | --- |
| [`bucket:SetTimeSpeed`](ref:method/Bucket:SetTimeSpeed), [`bucket:GetTimeSpeed`](ref:method/Bucket:GetTimeSpeed) | New: how many times faster than real time a bucket's clock runs, above 0 and at most 1440 (30 until set) | Use it where you made a minute last longer or shorter ([The main world's weather and time](routing-buckets.md#the-main-worlds-weather-and-time)) |
| [`bucket:IsTimeFrozen`](ref:method/Bucket:IsTimeFrozen) | New: whether a bucket's clock stands still | Nothing |
| `SetWeather`, `SetTime`, `SetTimeFrozen` on bucket 0 | They still raise without the setting, with another message, which names `resources_set_weather_time`; with it on they work | Ask `Server.GetSetting('resources_set_weather_time', false)` first if your resource runs on any server |
| A bucket that opens | Starts with bucket 0's time, weather, clock speed and stopped or running clock (before: its time and weather, running) | Nothing, unless you counted on a new bucket's clock running |
| Protocol | 25 | 26. Players need a game build of protocol 26 |

## What protocol 25 adds

Structs and GUIDs for natives. A native that takes a struct gets a
[`Native.Struct`](ref:function/Native.Struct), placed where the game places its own; a native
that takes a weapon's GUID gets the handle [`Native.Out('guid')`](ref:function/Native.Out) gave.
Natives that were refused only because a script could not give them that now run, and natives
that end the game when handed an empty buffer are now refused. Nothing renamed; nothing you
have stops working unless it called one of the natives now refused.

| Where | What changed | What you do |
| --- | --- | --- |
| [`Native.Struct`](ref:function/Native.Struct) | New: a struct to fill with `Set` and read with `Get`; an awaited call updates it | Use it where a native's reference says a parameter takes a struct ([Structs](natives.md#structs)) |
| [`Native.Out`](ref:function/Native.Out) | The kind `'guid'`: a handle for a weapon's GUID | Give the handle to a native whose parameter is `InventoryGuid*` |
| Now callable | `TASK_FOLLOW_NAV_MESH_TO_COORD`, `ATTACH_ENTITY_TO_ENTITY_PHYSICALLY`, `_CONSTRAIN_ENTITY_TO_ENTITY`, `_REPORT_PED_CRIME_WITH_ID`, `REPORT_CRIME`, `_MAKE_PED_REPORT_CRIME`, `_CREATE_SCRIPT_AREA`, `_SET_SCRIPT_AREA_SHAPE`, `GIVE_PLAYER_RAGDOLL_CONTROL`, `_GET_RANDOM_POINT_NEAR_COORDS`, `_STRING_TO_TEXT_LABEL` | Give them a `Native.Struct` as their reference says |
| Retyped parameters | `_GET_WANTED_INCIDENT_INFO`'s `outInfo` (was `Any`, now a struct); `_CAN_PED_EQUIP_WEAPON_GUID`'s and `_RELOAD_PED_WEAPON_BY_GUID`'s `guid` and `_GET_PED_EQUIPPED_WEAPON_GUID`'s `outGuid` (were `Any`, now `InventoryGuid*`); `_STRING_TO_TEXT_LABEL`'s `text` (now a string) | A number there was never valid (it ended the game); give a struct or a GUID's handle |
| Limits | `_STRING_TO_TEXT_LABEL`'s `bufferSize` is 1 to 512 | Nothing, unless you gave more |
| Now refused | 23 natives that read through an address stored in what they are given: the `_ANIMSCRIPT_` setters and `_ANIMSCRIPT_APPLY_ENTITY_ANIM_PARAM`, ten `_PLAY_HUD_MESSAGE_` natives, `_MODIFY_MARKER`, `_EVALUATE_NODE_TRANSFORMS`, `_PARSEDDATA_GET_SUBNODES`, `_INVENTORY_SET_TRANSACTION_ITEM_COLLECTION_INFO`, `START_NEW_SCRIPT_WITH_NAME_HASH`, `_SET_ENTITY_WEAPON_STORAGE` | They ended the game when called from a resource; remove the calls |
| Protocol | 24 | 25. Players need a game build of protocol 25 |

## What protocol 24 adds

The joining player's loading screen. A joining player's game keeps its loading screen up until
they stand at their spawn, with no cutscene of the game's story and no page over it. Nothing you
have stops working, but two things now happen later than before:

| Where | What changed | What you do |
| --- | --- | --- |
| [`player:Spawn`](ref:method/Player:Spawn), [`Player.OnSpawned`](ref:hook/Player.OnSpawned) | The first spawn after joining is confirmed (and `Player.OnSpawned` heard) when the player sees the world: once they were held at the spawn until the ground is loaded and the loading screen is down (before, at once when placed). A first spawn after a held spawn or a reconnect arrives under a short black fade and is confirmed when it lifts | Nothing; what you do on spawn (a notice, a weapon) now happens in view |
| Pages, menus and notices | Not drawn, and given no keys or mouse, while the joining player's loading screen is up; they load and get their messages meanwhile | Nothing ([Pages](pages.md#the-page-side)) |
| [`player:SetSpawnHold`](ref:method/Player:SetSpawnHold) | The player's game is told; the loading screen comes down for your screen instead of waiting for the spawn | Nothing ([A screen before the spawn](characters.md#a-screen-before-the-spawn)) |
| Protocol | 23 | 24. Players need a game build of protocol 24 |

## What protocol 23 adds

Colours in skins. A skin may carry `variants`, the colour key of each piece worn in another
colour than its normal one, and [`Wardrobe`](ref:class/Wardrobe) lists what a model can wear.
Nothing you have stops working: a skin without `variants` is what it was.

| Where | What is new | What you do |
| --- | --- | --- |
| [`Skin`](ref:shape/Skin) | The field `variants`: a piece to its colour key; [`GetSkin`](ref:method/Player:GetSkin) gives it when there are some | Nothing, unless you want pieces in another colour ([Colours](characters.md#colours)) |
| [`Wardrobe`](ref:class/Wardrobe) | A new group: a model's categories, pieces, outfits and the colour keys of its pieces, from the server's own table | Build clothing menus from it instead of lists in your resource ([Listing what a person can wear](characters.md#listing-what-a-person-can-wear)) |
| [`SkinResult`](ref:shape/SkinResult) | `missing` also lists a piece put on in its normal colour because the game has not the colour asked for | Nothing |
| Protocol | 22 | 23. Players need a game build of protocol 23 |

## What protocol 22 adds

Bigger and smaller servers. [`sv_maxclients`](ref:command/sv_maxclients) takes 1 to 2048 player
slots (it took 2 to 128): a server for one player, or one for thousands. Nothing you have stops
working.

| Where | What is new | What you do |
| --- | --- | --- |
| `server.cfg` | [`sv_maxclients`](ref:command/sv_maxclients) is 1 to 2048 | Nothing, unless you want more slots or a single one |
| Resources | [`Player.All`](ref:function/Player.All) and every loop over the players may see up to 2048 of them | Keep work done for every player each frame small |
| Protocol | 21 | 22. Players need a game build of protocol 22 |

## What protocol 21 adds

Animation options, blips' own names and colours, players passing through each other, weapon
attachments and vehicle upgrades. Nothing you have stops working; a clip without blend options
now blends over 125 milliseconds, as the game's own scripts do.

| Where | What is new | What you do |
| --- | --- | --- |
| [`Player`](ref:class/Player), [`Ped`](ref:class/Ped) | [`PlayAnimation`](ref:method/Player:PlayAnimation) and [`ped:PlayAnimation`](ref:method/Ped:PlayAnimation) take `ikFlags`, `blendInDuration` and `blendOutDuration`; dictionary and clip names may be up to 128 characters | Nothing, unless a clip should blend in or out faster or slower than 125 ms ([Emotes and item animations](emotes-and-item-animations.md)) |
| [`Blip`](ref:class/Blip) | The options `label` and `colour`; [`SetLabel`](ref:method/Blip:SetLabel), [`GetLabel`](ref:method/Blip:GetLabel), [`SetColour`](ref:method/Blip:SetColour), [`GetColour`](ref:method/Blip:GetColour) | Nothing, unless you want named or coloured blips |
| [`Player`](ref:class/Player) | [`SetCollidesWith`](ref:method/Player:SetCollidesWith), [`HasCollisionWith`](ref:method/Player:HasCollisionWith), [`SetCollidesWithPlayers`](ref:method/Player:SetCollidesWithPlayers), [`HasCollisionWithPlayers`](ref:method/Player:HasCollisionWithPlayers) | Nothing; see [Passing through other players](players.md#passing-through-other-players) |
| [`Player`](ref:class/Player) | [`GiveWeapon`](ref:method/Player:GiveWeapon)'s option `attachments`; [`SetWeaponAttachments`](ref:method/Player:SetWeaponAttachments), [`GetWeaponAttachments`](ref:method/Player:GetWeaponAttachments) | Nothing, unless you want parts on the weapons you give |
| [`Vehicle`](ref:class/Vehicle) | [`Vehicle.GetUpgrades`](ref:function/Vehicle.GetUpgrades); [`SetParts`](ref:method/Vehicle:SetParts) takes names with or without the `vehiclemod_` and `vehiclepreset_` prefixes, and takes off the parts a new list leaves out | Nothing; a part your new list leaves out now comes off ([Vehicles](vehicles.md)) |
| In-game functions | A screen fade a resource left asked for is taken back when the resource stops | Revoke your own fades all the same ([Fading the screen](natives.md#fading-the-screen)) |
| Protocol | 20 | 21. Players need a game build of protocol 21 |

## What protocol 20 adds

Players' own characters. Five methods of [`Player`](ref:class/Player) make a player a person of
their own and hold their spawn for a screen. See [Characters and clothing](characters.md).

It also adds the game systems: the phone, the wheels, the police and the rest, switches in
`server.cfg` that a resource may change for one player
([`player:SetGameSystem`](ref:method/Player:SetGameSystem)).

It also adds what the server and the games say to each other for a few things that need
nothing from resources: an order to write the flight recorder (for the console's
`flightrecord`), whether a player crouches, and the game's own phone for resources (see
[The phone](phone.md)).

It also moves voice onto datagrams of the game's connection instead of a stream of its own,
and adds the [`Voice`](voice.md) group: as many named ranges as you like, and channels.

| Where | What is new | What you do |
| --- | --- | --- |
| [`Player`](ref:class/Player) | [`SetSkin`](ref:method/Player:SetSkin), [`GetSkin`](ref:method/Player:GetSkin), [`ClearSkin`](ref:method/Player:ClearSkin), [`PreviewSkin`](ref:method/Player:PreviewSkin), [`SetSpawnHold`](ref:method/Player:SetSpawnHold) | Nothing, unless you make looks |
| Spawning | A returning player's spawn waits while their skin is made (up to 20 seconds) | Nothing: `player:Spawn` goes out when they are ready |
| Console | [`skin_clear`](ref:command/skin_clear) | Nothing |
| Reasons | [`'timeout'`](ref:reason/timeout): a player's game did not answer in time | Handle it where you handle `'gone'` |
| [`Voice`](voice.md) | Ranges, channels, talking, radio and listening | Nothing, unless you use voice |
| Console | [`set voice_radius <m>`](ref:setting/voice_radius) is also the range of every player a resource gave none | Nothing |
| Protocol | 19 | 20. Players need a game build of protocol 20 |

A game mode that spawns players at `Player.OnJoining` needs no change: its spawn waits. A
resource that changes players' models with natives in an in-game function fights the look the
server keeps: use `player:SetSkin` instead.

## What protocol 19 changed

Protocol 19 changed how the server and the game talk, three console commands, and the reference
that tools read.

| Where | Before | Now | What you do |
| --- | --- | --- | --- |
| Console | `hostname <name>` | [`sv_hostname <name>`](ref:command/sv_hostname) | Use the new name, in `Command.Run` too |
| Console | `maxclients <n>` | [`sv_maxclients <n>`](ref:command/sv_maxclients) | Use the new name, in `Command.Run` too |
| Console | `voice_radius <m>` | [`set voice_radius <m>`](ref:setting/voice_radius) | Use `set`, in `Command.Run` too |
| Permissions | `command.hostname`, `command.maxclients`, `command.voice_radius` | `command.sv_hostname`, `command.sv_maxclients`, `command.set` | Tell the server's owner which one your resource needs |
| Console | `set hostname ...`, `set maxclients ...` | Plain variables that change nothing | Use `sv_hostname` and `sv_maxclients` |
| Console | `set` of a line read at start only (the license key, the endpoint, the blocked names) | Refused, with a note to change `server.cfg` and restart | Nothing |
| Server program | `romevi-server inspect --name <x>` (the option did nothing) | Refused | Leave the option out |
| Protocol | 18: the server's orders to a game (spawn, teleport, damage, the time and weather...) as named messages | 19: each order in a typed form of its own | Nothing in a resource. Players need a game build of protocol 19 |
| Protocol | A game tolerated an older server | Only a game and a server of the same protocol talk | Nothing |
| Reference | Schema 2, with a list of events | Schema 3: no events | Tools: see [below](#for-tools-that-read-the-reference) |

`server.cfg` and the console share one list of commands now, so a command has the same name in
both. [`server.cfg`](../owners/server-cfg.md) files load as before, and lines that are gone keep
their notes.

## Entity data is new

Vehicles, peds, objects and pickups can carry named values that every resource shares, as players
do: [`entity:SetData`](ref:method/Entity:SetData), [`GetData`](ref:method/Entity:GetData),
[`GetAllData`](ref:method/Entity:GetAllData), [`ClearData`](ref:method/Entity:ClearData) and the
hook [`Entity.OnDataChanged`](ref:hook/Entity.OnDataChanged) (see [Entity data](entity-data.md)).
It stays on the server, so it needs no new protocol, and nothing you have changes. A resource
that kept such values in a table of its own by entity id can move them onto the entity, where
other resources read them too and they go when the entity does.

## The built-in character screen is gone

The server no longer carries a character screen of its own (the resource `character`, started
first of all). Nothing a resource calls changed.

- **What went:** the `character` resource inside the server, the `set character_creator`
  setting (a line that still sets it is skipped with a note in the log) and the
  `romevi-server export-resource` command.
- **What stays:** every skin method ([`SetSkin`](ref:method/Player:SetSkin),
  [`GetSkin`](ref:method/Player:GetSkin), [`ClearSkin`](ref:method/Player:ClearSkin),
  [`PreviewSkin`](ref:method/Player:PreviewSkin), [`SetSpawnHold`](ref:method/Player:SetSpawnHold)),
  the skins kept for players' accounts, which are made again before each spawn, and the
  console's [`skin_clear`](ref:command/skin_clear).
- **What to do:** a game mode that relied on the screen gives new players their skins itself,
  from a resource that calls `SetSkin` (see [Characters and clothing](characters.md)). A copy of
  the screen written out with `export-resource` is an ordinary resource now: `ensure character`
  starts it. A resource of yours named `character` no longer stands in for anything.

## Safe zones are gone

`Fight.AddSafeZone` and `Fight.RemoveSafeZone` were removed: the server no longer keeps areas
where nobody is hurt. A resource that still calls them stops with an error at that line
(`attempt to call a nil value`). Take the calls out. To keep players from being hurt in a place,
refuse the damage in [`Player.OnDamaged`](ref:hook/Player.OnDamaged) (see
[below](#damage-is-asked-first)); to stop explosions, projectiles and fire there, use
[`World.AddNoBlastZone`](ref:function/World.AddNoBlastZone), which stays. To let players pass
through each other there, see [Passing through other players](players.md#passing-through-other-players).

## Methods that only ran a native are gone

The script API has no method that does nothing but run one of the game's natives in one
player's game: the server keeps nothing of what such a method does, so a resource calls the
native itself, through [`player.Native`](natives.md). A resource that still calls a removed
method stops with an error at that line (`attempt to call a nil value`). Call the native
instead:

| Removed | Call this native instead |
| --- | --- |
| `player:SetWaypoint(position)` | `player.Native.Task._SET_NEW_WAYPOINT_AT_COORD(position.x, position.y, position.z, 0)` ([`_SET_NEW_WAYPOINT_AT_COORD`](ref:native/_SET_NEW_WAYPOINT_AT_COORD)) |
| `player:ClearWaypoint()` | `player.Native.Hud.SET_WAYPOINT_OFF()` ([`SET_WAYPOINT_OFF`](ref:native/SET_WAYPOINT_OFF)) |

The method checked that the position was three numbers on the map before it sent anything; the
native takes what it is given, so check a position that comes from a player before you pass it.
[The player's waypoint](blips-and-markers.md#the-players-waypoint) has a whole example.

## Looks are now skins

A player's person is called a **skin** now: the four methods of [`Player`](ref:class/Player)
and the two shapes they take and give are renamed. They work as before. A resource that still
calls an old name stops with an error at that line (`attempt to call a nil value`). Rename the
calls:

| Old | New |
| --- | --- |
| `player:SetLook(look)` | [`player:SetSkin(skin)`](ref:method/Player:SetSkin) |
| `player:GetLook()` | [`player:GetSkin()`](ref:method/Player:GetSkin) |
| `player:ClearLook()` | [`player:ClearSkin()`](ref:method/Player:ClearSkin) |
| `player:PreviewLook(look, position, heading)` | [`player:PreviewSkin(skin, position, heading)`](ref:method/Player:PreviewSkin) |
| Shape `Look` | [`Skin`](ref:shape/Skin) |
| Shape `LookResult` | [`SkinResult`](ref:shape/SkinResult) |
| Console `look_clear` | [`skin_clear`](ref:command/skin_clear) |

The skins a server kept stay as they were: each server keeps its players' skins in its own
database, never on the portal, so a player can have a different skin on every server.

## A vehicle's look is now its parts

The three methods of [`Vehicle`](ref:class/Vehicle) that give a vehicle a version of its model and
the game's parts are renamed, with the shape they take and give. They work as before. Rename the
calls:

| Old | New |
| --- | --- |
| `vehicle:SetLook(look)` | [`vehicle:SetParts(parts)`](ref:method/Vehicle:SetParts) |
| `vehicle:GetLook()` | [`vehicle:GetParts()`](ref:method/Vehicle:GetParts) |
| `vehicle:ClearLook()` | [`vehicle:ClearParts()`](ref:method/Vehicle:ClearParts) |
| Shape `VehicleLook` | [`VehicleParts`](ref:shape/VehicleParts) |

## Your scripts and manifests do not change otherwise

Apart from safe zones, [damage asked first](#damage-is-asked-first) and the
[methods that only ran a native](#methods-that-only-ran-a-native-are-gone), classes, groups,
methods, hooks and what their handlers get are as they were. So are the
manifest's keys, pages, in-game functions and natives. A resource written for the build before
this one starts on this one as it is.

Scripts never handled the server's orders to a game: they were the framework's own, and
resources heard the server through hooks then as now. A resource's own events
([`Event.On`](ref:function/Event.On), [`Event.Emit`](ref:function/Event.Emit)) did not change
either.

The one thing to look for: a resource that runs one of the three renamed commands.

```lua
-- Before this build: Command.Run('hostname "Leonida Freeroam"')
Command.Run('sv_hostname "Leonida Freeroam"')
Command.Run('sv_maxclients 16')
Command.Run('set voice_radius 30')
```

The same goes for a line a player runs through [`player:RunCommand`](ref:method/Player:RunCommand).
A resource needs the new command's permission to run it, given by the server's owner in
`permissions.cfg`:

```cfg
add_ace resource.my-admin command.sv_hostname allow
add_ace resource.my-admin command.set allow
```

## Damage is asked first

[`Player.OnDamaged`](ref:hook/Player.OnDamaged) now runs before the server lowers the player's
health, and it asks: a handler that returns `false` or calls
[`Event.Cancel()`](ref:function/Event.Cancel) refuses the hit, explosion or fire. A handler
that returns nothing allows, so a resource that only listened works as before, with two
differences:

- `hit.health` is the health the player will have if the hit stands; inside the handler,
  [`player:GetHealth()`](ref:method/Player:GetHealth) still reads the health before it.
- A handler that returns `false` (by accident, the result of a comparison) now refuses the hit.

[`Event.Cancel()`](ref:function/Event.Cancel) is new: it refuses a hook that asks, and stops a
resource's own event from reaching the handlers after the one that called it.

## For tools that read the reference

The reference (`romevi-api.json`, what the docs site, the editor extension and the MCP server
read) changed with the protocol:

- **`schema_version` is 3**, and `protocol` is 20 (19 in the build before). A tool that checks the schema accepts 3.
  Update the ROME VI extension for VS Code: an older one reads schema 2 only.
- **No events.** The `events` list, `counts.events` and the id kind `event` (`ref:event/...`)
  are gone. Scripts hear the server through hooks only: each class's `hooks`
  ([`Player.OnDamaged`](ref:hook/Player.OnDamaged)), with what a handler gets in `shapes`
  ([`PlayerHit`](ref:shape/PlayerHit)). Point a link to an event at its hook.
- **What only the events said is in the hooks now.** A vehicle proposed
  ([`Vehicle.OnProposed`](ref:hook/Vehicle.OnProposed)), a player entering one
  ([`Vehicle.OnEntering`](ref:hook/Vehicle.OnEntering)), a hit's `bone`
  ([`PlayerHit`](ref:shape/PlayerHit)) and a death's `killer`
  ([`PlayerDeath`](ref:shape/PlayerDeath)). The setting
  [`population_crowd`](ref:setting/population_crowd) no longer links to an event.
- **Commands.** `ref:command/hostname`, `ref:command/maxclients` and `ref:command/voice_radius`
  are gone. [`ref:command/sv_hostname`](ref:command/sv_hostname) and
  [`ref:command/sv_maxclients`](ref:command/sv_maxclients) cover `server.cfg`, the console and
  resources (their `contexts`), and [`ref:setting/voice_radius`](ref:setting/voice_radius) says
  `"console": "set"`.
- **`defined_in`** says where an entry is described in the server's source. Some of those
  places changed in this build: show it as a location, never use it as a key.
