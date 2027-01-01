---
title: Moving to protocol 42
description: What changed for resource authors in protocols 39 and 40 and when scripts became Pluto (protocol 38), and what changed in protocols 19 to 37 for authors and for tools that read the reference.
audience: developers
order: 26
section: Moving over
---

# Moving to protocol 42

This build of ROME VI speaks protocol 42. Since protocol 38, scripts and in-game functions run on **Pluto 0.14**, a
superset of Lua 5.5; before, they ran on Lua 5.4.

## New since protocol 42 came out

The protocol is the same, so older games go on playing on a newer server.

| Where | What changed | What you do |
| --- | --- | --- |
| [`RelationshipGroup`](ref:class/RelationshipGroup), [`group:SetFeeling`](ref:method/RelationshipGroup:SetFeeling), [`group:ClearFeeling`](ref:method/RelationshipGroup:ClearFeeling) | A feeling ends with the resource that set it, and every game puts back what it had, also after a clear and when a player leaves. Another resource's change of it answers `false, 'held'` and that resource's name. Groups, `other` and [`ped:SetGroup`](ref:method/Ped:SetGroup) take a 32-bit hash too (the game's own groups); `romevi_other_players` is refused | A resource that relied on its feelings staying after it stopped sets them again from the resource that keeps running ([Relationship groups](peds-and-objects.md#relationship-groups)) |
| [`Nui.SetFocus(player, false, true)`](ref:function/Nui.SetFocus), and [`Nui.SetFocus(false, true)`](ref:function/Nui.SetFocus@ingame) in an in-game function | Gives the page the mouse alone, and the player goes on walking and driving. It used to give the page nothing | To give everything back, call `Nui.SetFocus(player, false)` ([Focus](pages.md#focus)) |
| [`player:TakePhoto(width, camera)`](ref:method/Player:TakePhoto) | New: a screenshot from a place instead of the player's own view | Use it where the view of the player says too little ([A screenshot from a place](captures.md#a-screenshot-from-a-place)) |
| [`player:GetSpawnState`](ref:method/Player:GetSpawnState) | New: whether a resource ordered, holds or finished a player's spawn | Use it in a resource that spawns players only when no other one does |
| The resource `spawnmanager` | A new server starts with it: it spawns who joins, unless another resource does within a second or holds the spawn | A resource that takes longer holds the spawn with [`player:SetSpawnHold`](ref:method/Player:SetSpawnHold) ([The resource that spawns players](../owners/resources.md#the-resource-that-spawns-players)) |
| [`player:GetHeldWeapon`](ref:method/Player:GetHeldWeapon), [`Player.OnHeldWeaponChanged`](ref:hook/Player.OnHeldWeaponChanged) | New: the weapon a player holds, and when it changes | Use them instead of asking the game |
| [`bucket:SetWeatherPlan`](ref:method/Bucket:SetWeatherPlan), [`bucket:GetWeatherForecast`](ref:method/Bucket:GetWeatherForecast) | New: a bucket's weather planned ahead, and what comes next | Use them instead of a timer of your own |
| [`Timer.ServerNow`](ref:function/Timer.ServerNow) | New: one clock the server and every player's game share | Use it for countdowns every player sees alike |
| [`Drivetrain.Read`](ref:function/Drivetrain.Read) | New, in an in-game function: a car's gears | Use it for a gear display ([Gears](vehicles.md#gears-in-a-players-game)) |
| [`PersonalVehicle`](ref:class/PersonalVehicle) | New: vehicles players own, kept by the server over restarts; given, called, delivered and put away by resources | Use it instead of a table of your own ([Personal vehicles](personal-vehicles.md)) |
| [`player.LoadingScreen`](ref:class/PlayerLoadingScreen), [`player.SkyCamera`](ref:class/PlayerSkyCamera) | New: the loading screen, and a camera above the map, in a resource's hands. For a player whose ROME VI is older the camera's calls end with `unsupported` | Use them for a character screen or a scene before the spawn ([The join's camera](join-camera.md)) |
| [`player.CharacterSwitcher`](ref:class/PlayerCharacterSwitcher) | New: characters of your own on the key the story uses to switch, each with a portrait | Use it instead of a page of your own ([The character switcher](character-switcher.md)) |
| [`ped:SetFightStyle`](ref:method/Ped:SetFightStyle), [`ped:GetFightStyle`](ref:method/Ped:GetFightStyle) | New: how a shared ped fights hand to hand, kept by the server and given in every game | Use it instead of setting the style in the simulating game ([Fights: styles and falls](peds-and-objects.md#fights-styles-and-falls)) |
| [`vehicle:SetPaint`](ref:method/Vehicle:SetPaint), [`vehicle:GetPaint`](ref:method/Vehicle:GetPaint), [`vehicle:SetLivery`](ref:method/Vehicle:SetLivery), [`vehicle:AddParts`](ref:method/Vehicle:AddParts), [`vehicle:RemoveParts`](ref:method/Vehicle:RemoveParts), [`vehicle:GetAllParts`](ref:method/Vehicle:GetAllParts), [`Vehicle.OnPartsChanged`](ref:hook/Vehicle.OnPartsChanged) | New: a vehicle's paint, livery and parts are the same for every player, also what a player bought in the game's shops; paint goes by the game's own names | Use them for resprays and garages ([Paint and liveries](vehicles.md#paint-and-liveries)) |
| [`ped:KnockDown`](ref:method/Ped:KnockDown) | New: a shared ped falls, gets up by itself and goes on with its task. Where the player whose game simulates it has an older ROME VI it answers `false, 'unsupported'` | Handle the answer |
| [`phone:GetStockApp`](ref:method/PlayerPhone:GetStockApp), [`phone:AddApp`](ref:method/PlayerPhone:AddApp), [`phone:SetOwner`](ref:method/PlayerPhone:SetOwner) | New: entries in the phone's own apps, apps with a page or a list of yours, and whose phone it is | Nothing: what you have goes on working ([The phone](phone.md)) |
| [`Database`](ref:class/Database) | A call lets its thread wait for the answer, and other threads run meanwhile; it used to hold everything up. A statement has 2 seconds, not 100 ms. `BEGIN`, `COMMIT` and `SET` are refused | Do not read a value, change it in Lua and write it back: use one `UPDATE`, or a transaction ([While a call waits](storage.md#while-a-call-waits)) |
| [`Database.CreateTable`](ref:function/Database.CreateTable), [`Database.Save`](ref:function/Database.Save), [`Database.GetType`](ref:function/Database.GetType) | New: the owner may choose MySQL, MariaDB or PostgreSQL, and these work in each | Use them instead of `CREATE TABLE` and `ON CONFLICT` ([Tables for every database](storage.md#tables-for-every-database)) |
| [`Interaction.Create`](ref:function/Interaction.Create), [`Interaction.CreateOnModel`](ref:function/Interaction.CreateOnModel) | Take a list of options. The form with one table still works | See [Interactions with options](#interactions-with-options) |
| A resource's manifest | `manifest.toml` in place of `manifest.lua`, which is not read any more: the resource does not start | Write a `manifest.toml`. See [The manifest is TOML](#the-manifest-is-toml) |
| [`World.SetExplosionDamage`](ref:function/World.SetExplosionDamage), and scripts that name an explosion's type | The damage goes by the game's own types | See [Explosion types are the game's numbers](#explosion-types-are-the-games-numbers) |
| `aim_assist`, a [game system](game-systems.md) | New, and off by default: the game does not help players aim on a server any more | Turn it on for the players or buckets that should have it: `player:SetGameSystem('aim_assist', true)` |
| Door and window natives | Refused until the car's model is loaded | Try again a moment later ([Natives](natives.md)) |
| `Server.GetSetting('stamina')` | Nil: the owner has no such setting any more | Nothing: `SetGameSystem('stamina', ...)` and `IsGameSystemEnabled('stamina')` work as before |
| `SetGameSystem('story_door_locks', ...)` | An unknown name, so an error: the story's doors are always open | Take the call out; lock the doors you want locked with [`Door`](ref:class/Door) |

### The manifest is TOML

A resource's manifest is `manifest.toml`: a TOML file, read as data, with the same keys, limits and meaning as
before. Nothing in it runs. **A resource with only a `manifest.lua` does not start any more**; build 15 was the last
server that read one. Write a `manifest.toml` in the resource's folder as below, and delete `manifest.lua`. When both
files are there, `manifest.toml` counts.

```lua before
-- manifest.lua
description 'Shops for every district'
script 'server.lua'
dependencies { 'bank' }
permissions { screenshots = 'Staff look at your screen when you are reported' }
data_file { file = 'data/shelf.zmt', as = 'garage/shelf' }
compatible_mode 'on'
```

```toml
# manifest.toml
description = "Shops for every district"
scripts = ["server.lua"]
dependencies = ["bank"]
compatible_mode = true

[permissions]
screenshots = "Staff look at your screen when you are reported"

[[data_files]]
file = "data/shelf.zmt"
as = "garage/shelf"
```

| Before | Now |
| --- | --- |
| `version '1.0.0'` | `version = "1.0.0"`: a `=` between the key and its value |
| `scripts { 'a.lua', 'b.lua' }` | `scripts = ["a.lua", "b.lua"]`: square brackets |
| `script`, `file`, `dependency`, `needs_mod`, `dui_page`, `gfx_movie`, `ui_site`, `data_file`, `map` | The list's one name (`scripts`, `files`, `dependencies`...), also for one entry |
| A key written twice, whose lists added up | One list: a key is written once |
| `compatible_mode 'on'` or `'off'` | `compatible_mode = true` or `false` |
| `permissions { name = 'reason' }` | A `[permissions]` table, below the other keys |
| `data_files { { file = ..., as = ... } }` | A `[[data_files]]` table for each file, below the other keys |
| `-- a comment` | `# a comment` |

[The manifest](manifest.md) has every key. A tool that reads the reference finds each key's TOML in its `example`;
`aliases` of the manifest's keys is empty, since each has one name.

### Explosion types are the game's numbers

The server's table of what an explosion does to players went by numbers that are not this game's.
It now goes by the game's own, with the game's radius and damage. The number a script gives always
chose what the games show, and still does. What changes is the damage that goes with it:

| If your script | Then |
| --- | --- |
| Gives a rocket as 4, a car as 7, a molotov as 3 or tear gas as 21 | Give 38, 5, 2 and 14. 4 is high octane, 7 a petrol pump, 3 a volatile molotov, 21 a firework |
| Sets a type's damage with [`World.SetExplosionDamage`](ref:function/World.SetExplosionDamage) | Check the number against the [explosions](/catalog/explosions) of the game catalog. All of the damage is done within a quarter of the radius, for every type |
| Reads `explosion.type` in [`World.OnExplosion`](ref:hook/World.OnExplosion) | It was the game's number already: compare it with the same list |
| Sets nothing | Grenades reach 6 m instead of 8 and rockets 7 m instead of 10; steam, water and gas no longer kill |

### Interactions with options

An interaction has a list of options, each with its own `action` and `canInteract`. Nothing you have stops
working: a single table with a `label` counts as one option, and the log hints at it once for each resource.

| Where | What changed | What you do |
| --- | --- | --- |
| [`Interaction.Create`](ref:function/Interaction.Create), [`Interaction.CreateOnModel`](ref:function/Interaction.CreateOnModel) | The second argument is a list of options; `offset`, `facing` and `bucket` are in a third table | Write `{ { id = 'buy', label = 'Buy a coffee' } }` for `{ label = 'Buy a coffee' }` ([Interactions](interactions-and-menus.md#interactions)) |
| [`Interaction.CreateOnEvery`](ref:function/Interaction.CreateOnEvery), and an [`Area`](ref:class/Area) as the target | New: on every vehicle, ped, object or player, and everywhere in an area | Nothing |
| [`Interaction.CreateOnModel`](ref:function/Interaction.CreateOnModel) | Shared vehicles and peds of the model have the prompt too | Nothing |
| [`Interaction.OnUsed`](ref:hook/Interaction.OnUsed) | A fourth and a fifth argument: the option, and what it was used on | Nothing |
| Options on a ped or a player | They show in the game's focus: the player holds the focus button (L2 or LT on a pad), also for one option. While they are there, the game's own options for that person are off ([Interactions](interactions-and-menus.md#interactions)) | Nothing. Players need the mod of this version for it |

## Since protocol 40: what natives take

A call that worked goes on working.

| Where | What changed | What you do |
| --- | --- | --- |
| Text for an `Any` | Refused, on the server at once: no native reads text there | Give the number the native takes; for a name, `Hash.Of('name')` |
| 64-bit keys and handles | One the game cannot have given is refused before the call | Give what a native returned or the reference lists ([Arguments and results](natives.md#arguments-and-results)) |

## The configuration is TOML

The server reads `server.toml` ([table by table](../owners/server-toml.md)). A resource sees little
of it: [`Server.GetSetting`](ref:function/Server.GetSetting) and the console's names are the same.

| Where | What changed | What you do |
| --- | --- | --- |
| Your read-me | An owner writes your settings under `[variables]`, or `[variables.<resource>]` for names like `garage.price`, passwords in `secrets.toml`, permissions under `[permissions.resource.<name>]`, and your resource's name in `start` under `[resources]` | Show the TOML to paste |
| [`Command.Run('exec ...')`](ref:command/exec) | Applies a `.toml` file; it no longer runs a file of console lines | Run the commands one by one |
| [`Server.GetSetting`](ref:function/Server.GetSetting) of `hit_cover` | Gives `log` when nothing sets it (before: your default) | Nothing |
| The reference | Schema 4: a setting has `table`, `key`, `file_type`, `secret` and `console_example`; its `example` and `default` are TOML; `status` and `console` are gone from settings and commands. The file's other keys are settings too, such as [`ref:setting/network.listen`](ref:setting/network.listen). `ref:command/endpoint_add_udp`, `endpoint_add_tcp`, `add_blocked_name` and `sets` are gone | A tool that checks the schema accepts 4 |

## What protocol 42 adds

**Angles are degrees** in every function of ROME VI, given and taken. Only the game's own natives count
radians ([Natives](natives.md)). A plain `player:Notify` shows the game's help box: see
[Notices are always whole](#notices-are-always-whole).

| Where | What changed | What you do |
| --- | --- | --- |
| The manifest key [`permissions`](ref:manifest/permissions) | New: a resource names what it wants of players, with a reason. Players are asked once, in their launcher, before they join; nothing is asked while they play | Name `email` and `about` there if your scripts ask for them ([Permissions](manifest.md#permissions)) |
| [`player:TakePhoto`](ref:method/Player:TakePhoto) | Needs `permissions = { screenshots = "..." }`; the player allows it in their launcher before they join. A refusal reads `the player did not allow screenshots` | Name it, with the reason ([Screenshots of players](captures.md)) |
| [`player:RecordVoice`](ref:method/Player:RecordVoice), [`Recording`](ref:class/Recording) | New: a recording of a player's microphone into a file of your resource's, if the player allowed it before they joined | Use it for voicemails and reports ([Recordings of players](recordings.md)) |
| [`player:RecordScreen`](ref:method/Player:RecordScreen) | New: a recording of a player's game into an MP4 file of your resource's, if the player allowed it before they joined | Use it for replays and reports ([Recordings of players](recordings.md#recording-the-game)) |
| [`VoicePlayback`](ref:class/VoicePlayback) | New: a voice recording played to players through voice, placed or to chosen players | Use it to play a voicemail or a radio message ([Playing a recording](voice.md#playing-a-recording)) |
| [`player:GetProfile`](ref:method/Player:GetProfile) | `screenshots` is no field any more: naming it is an error | Take it out |
| [`player:GetProfile`](ref:method/Player:GetProfile) of `email` or `about` | An error in the script when the manifest does not name the field; a player who was not asked is answered at once, as refused | The same |
| [`ui_sites`](ref:manifest/ui_sites) | Counts without a page too; each site is asked about before the join | Give the reason with `permissions = { sites = "..." }` |
| [`Blip.Create`](ref:function/Blip.Create), [`blip:SetSeenAtEveryZoom`](ref:method/Blip:SetSeenAtEveryZoom) | New: the option `everyZoom` keeps a blip's icon on the big map however far out the player zooms | Use it for the few places players must always find ([Blips and markers](blips-and-markers.md)) |
| [`Fight.SetFriendlyFire`](ref:function/Fight.SetFriendlyFire), [`player:SetInvincible`](ref:method/Player:SetInvincible) | The shooter's game shows no hit marker on whoever they cannot hurt | Nothing ([Hit markers](fights.md#hit-markers)) |
| [`vehicle:IsDoorOpen`](ref:method/Vehicle:IsDoorOpen), [`vehicle:SetDoorOpen`](ref:method/Vehicle:SetDoorOpen), [`vehicle:GetOpenDoors`](ref:method/Vehicle:GetOpenDoors), `doorsOff` of [`VehicleCondition`](ref:shape/VehicleCondition) | Door numbers go to 31, not 5: every door of a vehicle is the same for everyone. 6 and up no longer raise, and both lists can name them | Nothing, unless you count on the six doors ([Doors](vehicles.md#doors)) |
| [`ParticleEffect`](ref:class/ParticleEffect) | New: the game's particle effects, once or looped, for every player near them | Use it instead of starting effects in each player's game ([Particle effects](particle-effects.md)) |
| [`player:GetHeading`](ref:method/Player:GetHeading), [`entity:GetHeading`](ref:method/Entity:GetHeading), [`entity:GetRotation`](ref:method/Entity:GetRotation), [`entity:AskBone`](ref:method/Entity:AskBone) | Give degrees | Nothing |
| [`player:Spawn`](ref:method/Player:Spawn), [`entity:SetHeading`](ref:method/Entity:SetHeading), [`entity:SetRotation`](ref:method/Entity:SetRotation), [`ped:TurnTo`](ref:method/Ped:TurnTo), the rotation in `AttachTo` and of a [`Marker`](ref:class/Marker) | Take degrees, and every game shows them so | Nothing |
| `player.Native` and `Native` | The game's own natives count radians | `math.rad` for what you give, `math.deg` for what you get ([Natives](natives.md)) |
| [`entity:GetSimulator`](ref:method/Entity:GetSimulator), [`Entity.OnSimulatorChanged`](ref:hook/Entity.OnSimulatorChanged) | What a game goes silent about goes to another game after 3 seconds, or waits with no simulator | Nothing ([Who simulates it](vehicles.md#who-made-it-and-who-simulates-it)) |
| [`Map.SetBounds`](ref:function/Map.SetBounds), [`Map.ClearBounds`](ref:function/Map.ClearBounds), [`Map.GetBounds`](ref:function/Map.GetBounds), [`Map.GetAllBounds`](ref:function/Map.GetAllBounds) | New: a resource says which box its map fills. On a map outside the game's own world, thrown and fired things then live, and nobody dies for being out of bounds | Call it when a resource with such a map starts ([Maps far from the game's own world](custom-assets.md#maps-far-from-the-games-own-world)) |
| [`vehicle:SetAlarm`](ref:method/Vehicle:SetAlarm), [`vehicle:IsAlarmOn`](ref:method/Vehicle:IsAlarmOn), [`Vehicle.OnAlarmChanged`](ref:hook/Vehicle.OnAlarmChanged) | New: a car's alarm sounds for every player near it, also when the game itself sets one off; the server starts and ends it and tells you | Use them instead of starting an alarm in each player's game ([Alarm](vehicles.md#alarm)) |
| [`vehicle:GetFuel`](ref:method/Vehicle:GetFuel), [`vehicle:SetFuel`](ref:method/Vehicle:SetFuel), [`Vehicle.OnFilledUp`](ref:hook/Vehicle.OnFilledUp) | New: the server holds what is in every vehicle's tank, the same for whoever drives it next. A level that rises in one player's game without the server's word is put back | Fill a tank with `SetFuel`, not with a native in one player's game ([Fuel](vehicles.md#fuel)) |

### Notices are always whole

[`player:Notify(text)`](ref:method/Player:Notify) without a `kind` is the game's help box
(`'tip'`), which shows the whole text; `kind = 'toast'` is a line of the feed. A text that a card, a headline or a banner has no room for is shown in the help box
instead of being cut, and a text may have 200 letters, with line breaks. `<`, `>` and `&` are shown as
they are, not taken as markup.

## What protocol 41 adds

Nothing for your scripts. ROME VI also runs [as a mod in other game runtimes](../players/other-launchers.md), and such a
game names its runtime to the server, which writes it in its log. Everything below holds there as well.

## What protocol 40 adds

### Bones and sizes

Nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`Model`](ref:class/Model), [`entity:GetBonePosition`](ref:method/Entity:GetBonePosition), [`entity:GetBones`](ref:method/Entity:GetBones), [`entity:GetSize`](ref:method/Entity:GetSize) | New: a model's size and bones, on the server | Use them for trunks, doors and handles instead of offsets of your own ([Bones and sizes](peds-and-objects.md#bones-and-sizes)) |
| [`entity:AskBone`](ref:method/Entity:AskBone), [`player:AskBone`](ref:method/Player:AskBone) | New: where a bone is now, from the simulating game | Use them where you ran `GET_WORLD_POSITION_OF_ENTITY_BONE` in a game |

### How one vehicle drives

Nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`vehicle:SetHandling`](ref:method/Vehicle:SetHandling), [`vehicle:GetHandling`](ref:method/Vehicle:GetHandling) | New: power, top speed and grip of one vehicle, in percent, for every driver | Use it instead of running handling natives in the driver's game and again at each `Entity.OnSimulatorChanged` ([Handling](vehicles.md#handling)) |

### Doors the server holds open

Nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`door:SetOpen`](ref:method/Door:SetOpen), [`door:GetOpen`](ref:method/Door:GetOpen) | New: a door, gate or garage door opened, shut and held there for everyone, over a time you choose | Use it instead of moving a door in each player's game ([Garage doors, gates and vaults](peds-and-objects.md#garage-doors-gates-and-vaults)) |
| [`door:Remove`](ref:method/Door:Remove) | A door that was locked is unlocked again when it goes back to the game | Nothing |

### The items the game lays out

A game system an owner can turn off, and a resource for one player or one bucket
([`player:SetGameSystem`](ref:method/Player:SetGameSystem),
[`bucket:SetGameSystem`](ref:method/Bucket:SetGameSystem)): [`world_loot`](ref:setting/world_loot),
whether the guns, drugs, jewellery, cash and other items the game itself lays out are there to take,
and whether its safes and cash registers hold anything. On unless set, as before. Five more decide for
one kind of place each and follow it until somebody sets them:
[`gun_shop_loot`](ref:setting/gun_shop_loot), [`jewelry_store_loot`](ref:setting/jewelry_store_loot),
[`shop_loot`](ref:setting/shop_loot), [`register_loot`](ref:setting/register_loot) and
[`safe_loot`](ref:setting/safe_loot).

## What protocol 39 changes

### How tall a person stands

A skin may say how tall the person stands (see [Height and
build](characters.md#height-and-build)). Skins without a height are as before.

| Where | What changed | What you do |
| --- | --- | --- |
| The shape [`Skin`](ref:shape/Skin) | New field `height`: 162 to 192 centimetres in steps of 5 | A clothing menu that builds a new skin from the player's copies `height` too, or they go back to the model's own |
| The shape [`SkinResult`](ref:shape/SkinResult) | New field `reason`: `'unsupported'` when their game could not give the height | Nothing, unless you want to tell them |
| Three natives | They set a height, not dirt: `_SET_MISSION_ENTITY_DIRT_PRESET` is now [`_SET_PED_HEIGHT_IN_CENTIMETRES`](ref:native/_SET_PED_HEIGHT_IN_CENTIMETRES), `_SET_MISSION_ENTITY_DIRT_LEVEL` is [`_SET_PED_HEIGHT_IN_FEET_AND_INCHES`](ref:native/_SET_PED_HEIGHT_IN_FEET_AND_INCHES), `_SET_DIRT_PRESET_ON_OUTFIT_COLLECTION` is [`_SET_HEIGHT_OF_OUTFIT_COLLECTION`](ref:native/_SET_HEIGHT_OF_OUTFIT_COLLECTION) | Use the new names; for a height everyone sees, use the skin |

### Vehicles held in place and invincible

Vehicles held in place and invincible vehicles. Nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`vehicle:SetFrozen`](ref:method/Vehicle:SetFrozen), [`vehicle:IsFrozen`](ref:method/Vehicle:IsFrozen) | New: a vehicle no game moves | Use it where you ran `FREEZE_ENTITY_POSITION` in every game |
| [`vehicle:SetInvincible`](ref:method/Vehicle:SetInvincible), [`vehicle:IsInvincible`](ref:method/Vehicle:IsInvincible) | New: a vehicle nothing damages | Use it where you ran `SET_ENTITY_INVINCIBLE` in every game |
| [`entity:SetShownTo`](ref:method/Entity:SetShownTo), [`entity:GetShownTo`](ref:method/Entity:GetShownTo) | New: a vehicle, ped or object always or never sent to one player | Nothing |

### Prompts on models

Prompts on every object of a model, words for one player, and an offset that turns with what it is on.

| Where | What changed | What you do |
| --- | --- | --- |
| `offset` of [`Interaction.Create`](ref:function/Interaction.Create) | It is in metres to the right, the front and up of the vehicle, ped, object or player, and turns with it. It was along the world's axes, and the game put such a prompt in the wrong place | Check the offsets you set; one that is only up stays as it is |
| [`Interaction.CreateOnModel`](ref:function/Interaction.CreateOnModel) | New: a prompt on every object of a model ([On every object of a model](interactions-and-menus.md#on-every-object-of-a-model)) | Use it instead of one interaction for each place |
| [`interaction:SetLabelFor`](ref:method/Interaction:SetLabelFor) | New: other words for one player | Nothing |
| [`Interaction.OnUsed`](ref:hook/Interaction.OnUsed) | A third argument: where it was used | Nothing |

### Objects and vehicles fastened to something

Objects and vehicles fastened to something, and objects without collision. Nothing you have stops
working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`object:AttachTo`](ref:method/Object:AttachTo), [`vehicle:AttachTo`](ref:method/Vehicle:AttachTo), their `Detach` and `GetAttachedTo`, [`Entity.OnDetached`](ref:hook/Entity.OnDetached) | New: a prop in a hand, a car on a truck, the same in every game | Use them where you ran `ATTACH_ENTITY_TO_ENTITY` in every game ([A prop in a hand, a car on a truck](peds-and-objects.md#a-prop-in-a-hand-a-car-on-a-truck)) |
| [`player:GetAttachedEntities`](ref:method/Player:GetAttachedEntities), [`entity:GetAttachedEntities`](ref:method/Entity:GetAttachedEntities) | New: what is fastened to them. `player:GetAttached` still lists players only | Nothing |
| [`object:SetCollision`](ref:method/Object:SetCollision), [`object:HasCollision`](ref:method/Object:HasCollision) | New | Use it for previews |

### Weapons taken

`RemoveWeapon` takes the weapon out of the player's game.

| Where | What changed | What you do |
| --- | --- | --- |
| [`player:RemoveWeapon`](ref:method/Player:RemoveWeapon) | The weapon leaves the player's hands and their weapon wheel (before, the server only forgot it) | Nothing; drop a workaround that disabled or replaced the weapon |
| [`player:RemoveWeapon(weapon)`](ref:method/Player:RemoveWeapon) | New: name a weapon to take that one, whoever gave it | Use it for a weapon a player picked up, or the old one after a second `GiveWeapon` |
| [`ped:RemoveWeapon`](ref:method/Ped:RemoveWeapon) | The same for a shared person | Nothing |

### Ammunition is the server's

The server holds every player's rounds ([Weapons and ammunition](weapons-and-ammunition.md)). A shot
without a round hurts nobody, a session starts with what the server holds, and rounds the game's
own world hands out are taken back unless a resource agrees.

| Where | What changed | What you do |
| --- | --- | --- |
| Ammunition set with natives (`SET_PED_AMMO_BY_TYPE`, `SET_AMMO_IN_CLIP`...) | It does not last: the player's game goes back to what the server holds | Use [`player:GiveAmmo`](ref:method/Player:GiveAmmo), [`SetAmmo`](ref:method/Player:SetAmmo) and [`RemoveAmmo`](ref:method/Player:RemoveAmmo) |
| [`player:GiveWeapon`](ref:method/Player:GiveWeapon) | New option `ammo`; without it the player keeps what the game gives the weapon with, as before | Nothing, or say how many rounds |
| The game's own shops and crates | Their rounds need a yes | Return `true` in [`Player.OnAmmoChanging`](ref:hook/Player.OnAmmoChanging) for what players may keep |

### Deaths: the server brings players back

| Where | What changed | What you do |
| --- | --- | --- |
| A player's death | The server spawns a dead player by itself after 8 seconds ([`death_system`](ref:setting/death_system), on by default). Before, a dead player stayed dead until a resource spawned them | **A game mode with a downed state, or a wait longer than 8 seconds, calls `Bucket.Get(0):SetGameSystem('death_system', false)`** ([Respawning after a death](fights.md#respawning-after-a-death)). One that spawns its dead sooner changes nothing: its spawn comes first |
| [`death_filter`](ref:setting/death_filter) | On by default: the game's own death look shows. It and `wasted_screen` count only with `death_system` on | Set it off to keep the look away |
| [`minimap_auto_hide`](ref:setting/minimap_auto_hide) | On by default: hiding the minimap is the player's own choice again | Set it off to keep the minimap on for everyone |

## Moving to protocol 38: Pluto

**Most resources need no change.** Start yours and read the console: a line that starts with
`warning:` names the script, the line and what to look at. No class, method, hook or setting of the
API is renamed by this move. Players need a game build of protocol 38.

What you may use now is in [The language: Pluto](pluto.md).

### File names

They stay as they are: scripts and maps end in `.lua`. Pluto is the
language inside them. A file that ends in `.pluto` is not read: the console names it and asks you to
rename it to `.lua`.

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
server.lua line 2: this is not valid Pluto: function arguments expected near '<eof>'. 'new' is a keyword of Pluto: rename it, or put compatible_mode = true in the manifest to write this resource as plain Lua
```

As a field (`t.new`, `{ class = 1 }`, `shop:new()`) or a `goto` label, a word needs nothing. For the
rest there are three ways out:

1. **Say so in the manifest.** The seven words are then plain names in every script and in-game
   function of the resource:

   ```toml
   # manifest.toml
   compatible_mode = true
   scripts = ["server.lua"]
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

## Moving from protocol 18 to 37

The rest of this page is for resources written before protocol 37. **Manifests do not change, and
scripts change only if they use safe zones, a player's look, a vehicle's look or the `name_plates` or
`character_wheel` game systems** (see [Safe zones are gone](#safe-zones-are-gone),
[Looks are now skins](#looks-are-now-skins),
[A vehicle's look is now its parts](#a-vehicles-look-is-now-its-parts) and
[Names over heads are gone](#names-over-heads-are-gone)).

### Telemetry has no setting

| Where | What is new | What you do |
| --- | --- | --- |
| `telemetry` | Gone: a server can no longer turn telemetry off ([Telemetry](../owners/server-toml.md#telemetry)) | Nothing |

## What protocol 37 adds

Shots and aiming for server scripts. Nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`Player.OnShot`](ref:hook/Player.OnShot) | New: every shot a player's game reports, before it is judged | A resource that polled `IS_PED_SHOOTING` in every game and reported each shot listens here instead ([Shots and aiming](fights.md#shots-and-aiming)) |
| [`player:IsAiming`](ref:method/Player:IsAiming), [`player:GetAimPosition`](ref:method/Player:GetAimPosition), [`player:GetAimTarget`](ref:method/Player:GetAimTarget), [`Player.OnAimingAt`](ref:hook/Player.OnAimingAt) | New: what a player aims at, as the shared player, ped, vehicle or object | Nothing |
| Protocol | 36 | 37. Players need a game build of protocol 37 |

## What protocol 36 changes

Every game speaks protocol 36 now: players need a game build of protocol 36.

### Attaching a player

Attaching a player to a player, a ped, a vehicle or an object, held by the server. Nothing you
have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`player:AttachTo`](ref:method/Player:AttachTo), [`player:Detach`](ref:method/Player:Detach), [`player:GetAttachedTo`](ref:method/Player:GetAttachedTo), [`player:GetAttached`](ref:method/Player:GetAttached), [`Player.OnDetached`](ref:hook/Player.OnDetached) | New: every game shows the fastened player on the target, and the server lets them go when the target dies, leaves or changes bucket | A resource that ran `ATTACH_ENTITY_TO_ENTITY` in every game (an escort, a carry) calls `player:AttachTo` once instead ([Attaching a player](players.md#attaching-a-player)) |
| Seats | A fastened player's game is refused a seat (`attached`) | Let them go before seating them, or use `player:PutInVehicle`, which does |

### Fireproof vehicles and jumping out

Nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`vehicle:SetFireproof`](ref:method/Vehicle:SetFireproof), [`vehicle:IsFireproof`](ref:method/Vehicle:IsFireproof) | New: a vehicle that breaks but neither burns nor blows up of itself | Nothing |
| [`player:LeaveVehicle`](ref:method/Player:LeaveVehicle) | Takes `{ jump = true }`: they jump out at once and the vehicle goes on | Nothing: without it the vehicle still stops first |

## What protocol 35 changes

Nothing renamed; nothing you have stops working.

### Entries and pages in the pause menu

Resources can add entries to the game's own pause (Esc) menu, each with pages of buttons,
switches, sliders and choices ([The pause menu](pause-menu.md)).

| Where | What is new | What you do |
| --- | --- | --- |
| [`PauseEntry`](ref:class/PauseEntry), [`PausePage`](ref:class/PausePage) | New: entries, and the pages they open | Use them for settings a player changes now and then, instead of a page of your own |
| [`PauseMenu.SetGameEntry`](ref:function/PauseMenu.SetGameEntry) | New: hides or renames the few entries of the game's own a player can do without | Nothing |

### Fuel, vehicle damage and game movies

| Where | What is new | What you do |
| --- | --- | --- |
| [`vehicle_fuel_use`](ref:setting/vehicle_fuel_use) | How fast vehicles use fuel, 1 as in the game, 0 none | Tell owners to set 0 when your resource has a fuel system of its own ([Fuel](vehicles.md#fuel)) |
| [`reduced_vehicle_damage`](ref:setting/reduced_vehicle_damage) | The server decides it now, off by default; the player's own choice in the game's Settings has no effect on a server | Nothing |
| The kill shot and crash cameras | Never play on a server | Nothing |
| [`gfx_movies`](ref:manifest/gfx_movies) | New manifest key: game movies, checked for now and not shown yet | Nothing |

## What protocol 34 changes

### Broken doors, tyres and windows

A car's torn-off doors, burst tyres and missing windows, the same in every player's game and set
by resources (see [Vehicles](vehicles.md#broken-doors-tyres-and-windows)). Nothing renamed;
nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`vehicle:GetCondition()`](ref:method/Vehicle:GetCondition), [`vehicle:SetCondition(condition)`](ref:method/Vehicle:SetCondition) | New: the parts that are broken, and a resource's own for every game | Save and restore a car's damage with them |
| [`vehicle:Repair()`](ref:method/Vehicle:Repair) | New: the whole car repaired in every game | Use it instead of the repair native in one player's game: parts repaired there break again |
| [`Vehicle.OnConditionChanged`](ref:hook/Vehicle.OnConditionChanged) | New: a part broke or came back | Nothing, unless you want to hear it |
| The reason `'destroyed'` | A wreck is neither broken nor repaired | Handle it where you repair cars |

## What protocol 33 changes

### Voice effects

How a voice sounds, as resources choose it: a radio's thin sound, a muffled voice, a hall's echo.
Every voice sounds as before until a resource says otherwise, and who hears whom does not change.

| Where | What is new | What you do |
| --- | --- | --- |
| [`Voice.SetEffect`](ref:function/Voice.SetEffect), [`Voice.RemoveEffect`](ref:function/Voice.RemoveEffect), [`Voice.GetEffects`](ref:function/Voice.GetEffects) | New: named effects, up to 64 on a server | Define what your radio or phone sounds like |
| [`Voice.SetChannelEffect`](ref:function/Voice.SetChannelEffect), [`Voice.SetPlayerEffect`](ref:function/Voice.SetPlayerEffect), [`Voice.SetListenerEffect`](ref:function/Voice.SetListenerEffect), [`Voice.SetPairEffect`](ref:function/Voice.SetPairEffect) | New: give an effect to a channel, a speaker, a listener or a pair ([Voice](voice.md)) | Nothing, unless you want one |

## What protocol 32 changes

### Broken and looted map objects

The map's broken and looted objects. A display case a player smashes, or a till they empty, is
broken and empty in every game near it, and a player who comes later finds it so. Resources read,
set and put back those objects, and hear each change. Nothing you have stops working.

| Where | What is new | What you do |
| --- | --- | --- |
| [`World.GetMapObjects`](ref:function/World.GetMapObjects), [`World.SetMapObject`](ref:function/World.SetMapObject), [`World.ResetMapObjects`](ref:function/World.ResetMapObjects) | New: the objects of the map the server holds as broken or looted, by bucket | Use them for robberies and the like ([Broken and looted map objects](map-objects.md)) |
| [`World.OnMapObjectChanged`](ref:hook/World.OnMapObjectChanged) | New: heard for each change, with the player who made it | Pay or punish there |
| `server.toml` | [`map_object_reset_seconds`](ref:setting/map_object_reset_seconds): how long an object stays broken or looted | Nothing, unless 30 minutes does not suit you |

### Bodies and weapons left behind

Two game systems an owner can turn off, and a resource for one player
([`player:SetGameSystem`](ref:method/Player:SetGameSystem)): [`body_loot`](ref:setting/body_loot),
whether people who are down can be searched, and [`weapon_drops`](ref:setting/weapon_drops),
whether they leave weapons behind. Both are on unless set, as before.

## What protocol 31 changes

### Sites on the web need the player's yes

**If a page of yours loads anything from the web, put it in the resource.** Your manifests do not
change, but a site a page lists in [`ui_sites`](ref:manifest/ui_sites) is reached only once the
player ticked it for your server. Their game asks them the first time; until then, and after a no,
every request to it fails as if the site were down, and the rest of the page loads as always.

| Where | What changed | What you do |
| --- | --- | --- |
| Libraries (`<script src="https://...">`), style sheets and fonts from the web | Not there until the player allows the site, so the page may not start or looks wrong | Download them, put them beside your page, list them in `files` and load them from there; then take the site out of `ui_sites` |
| Pictures, videos and services that must come from the web | The same | Keep the site in `ui_sites`, and make the page work, or say what is missing, without it |
| A frame of an allowed site | What it asks for and is sent on (redirected) to another address fails | Use the final address |
| The server's radio station ([`radio_station_url`](ref:setting/radio_station_url)) | Silent for a player until they allow its site | Nothing |

Nothing on your server can answer for the player, or see what they answered. See
[Pages](pages.md).

### Changes never set a moving vehicle back; rotation and doors

Changes that never set a moving vehicle back, an entity's whole rotation and a vehicle's doors.
When a resource changes a vehicle, ped or object that a player's game simulates, that game takes
up only what the resource changed and goes on with the rest: a car whose heading, engine, health
or door a resource changes at speed drives on from where it is (before, it was put back to where
the server last had it). Nothing renamed; nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`entity:SetHeading`](ref:method/Entity:SetHeading), [`vehicle:SetEngineOn`](ref:method/Vehicle:SetEngineOn), [`vehicle:SetEngineHealth`](ref:method/Vehicle:SetEngineHealth), [`vehicle:SetBodyHealth`](ref:method/Vehicle:SetBodyHealth), [`vehicle:Destroy`](ref:method/Vehicle:Destroy), [`entity:SetVelocity`](ref:method/Entity:SetVelocity), [`ped:SetHealth`](ref:method/Ped:SetHealth), [`ped:SetArmour`](ref:method/Ped:SetArmour) | The simulating game takes up only that value; the vehicle or ped stays where that game has it | Nothing. Only [`SetPosition`](ref:method/Entity:SetPosition) moves an entity |
| [`entity:GetRotation`](ref:method/Entity:GetRotation), [`entity:SetRotation`](ref:method/Entity:SetRotation) | New: pitch, roll and heading in degrees; a ped shows its heading only | Use it to lay an object flat or roll a car ([Place and movement](vehicles.md#place-and-movement)) |
| [`vehicle:IsDoorOpen`](ref:method/Vehicle:IsDoorOpen), [`vehicle:GetOpenDoors`](ref:method/Vehicle:GetOpenDoors), [`vehicle:SetDoorOpen`](ref:method/Vehicle:SetDoorOpen) | New: a vehicle's doors, kept by the server and shown in every game | Use them where you opened a door with a native in one game ([Doors](vehicles.md#doors)) |
| The reason `destroyed` | New: `SetDoorOpen` on a wreck answers `false, 'destroyed'` | Nothing |
| A parked car's doors | Follow the game that simulates it, driven or not (before, only while someone drove it) | Nothing |

## What protocol 30 changes

Five of the owner's switches are gone, and what they did is now fixed on every server. Nothing
was added, and nothing else renamed.

| What is gone | What every server does now |
| --- | --- |
| `name_plates` | The game draws no names over other players' heads; a resource draws its own ([below](#names-over-heads-are-gone)) |
| `map_idle_entry` | The game's own "Explore Leonida" entry is never on the map |
| `body_poses` | Other players' bodies show as their own games drew them |
| `body_pose_clips` | The clips each player's body plays go with its pose and play on their stand-ins |
| `character_wheel` | The story's character switch is disabled, always; its key shows the characters a resource adds ([The character switcher](character-switcher.md)) |

| Where | What changed | What you do |
| --- | --- | --- |
| `name_plates`, `map_idle_entry`, `body_poses`, `body_pose_clips`, `character_wheel` | Removed: they are no settings any more | Nothing |
| [`player:SetGameSystem`](ref:method/Player:SetGameSystem), [`player:IsGameSystemEnabled`](ref:method/Player:IsGameSystemEnabled) | `'name_plates'` and `'character_wheel'` are no game systems any more: the call raises an error that names the closest one | Take the call out; draw names yourself ([below](#names-over-heads-are-gone)) |
| [`player:GetGameSystems`](ref:method/Player:GetGameSystems) | The table has no `name_plates` and no `character_wheel` | Nothing, unless you read them: names over heads are never drawn and the character wheel is always disabled |
| [`Server.GetSetting`](ref:function/Server.GetSetting) | The five names are no settings any more: it gives the default you pass | Don't ask for them |

### Any number of resources, and the database

Any number of resources on one server, and two fixes to `Database`. There is no longer a
limit on how many resources a server runs (it was 64), so a full game mode with its libraries
fits on one server. Nothing renamed; nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| Resources on one server | No limit (before: 64, and `ensure` past it said `resource limit exceeded`) | Nothing |
| A chain of dependencies | Any length (before: at most 64 deep, part of the old limit); a cycle is still refused, its error naming it | Nothing |
| A nil at the end of `params` | Its `?` gets `NULL` (before: the value was lost, and the statement raised for too few values). So does a value forgotten at the end; with no `params` at all it still raises | Declare columns that must have a value `NOT NULL` |
| `params` from `table.pack(...)` | Taken: its `n` counts the values, nils at the end included (before: the key `n` raised) | Nothing |
| [`Database.HasTable`](ref:function/Database.HasTable), [`Database.Columns`](ref:function/Database.Columns) | New: whether a table is there, and its columns ([Tables and columns](storage.md#tables-and-columns)) | Use them where you wanted `PRAGMA table_info` or `sqlite_master`; pragmas stay refused |

### Money methods may answer `unsupported`

A server's owner can now turn the server's money off (`set money_enabled off`), for resources
that keep their own. Nothing changes on a server that leaves it on, the default. On one that
turns it off, the money methods (`SetCash`, `AddCash`, `RemoveCash`, `SetBank`, `AddBank`,
`RemoveBank`, `Deposit`, `Withdraw`, `Player.SetMoney`) answer `false, 'unsupported'`,
`player:GetCash()` and `player:GetBank()` give 0 and `Player.GetMoney` nil, and the money hooks
are never heard. A resource that pays or charges should check the answer, or read
`Server.GetSetting('money_enabled', true)` when it starts. See
[Running your own money](money.md#running-your-own-money).

### What a player cannot see stays out of their game

Players are told less about whom they cannot see. Nothing you have stops working, and no name
changed.

| Where | What changed | What you do |
| --- | --- | --- |
| Proximity voice | A speaker a wall hides is still heard from where they stand: the voice carries the place | Nothing |
| Skins, weapon attachments, sits, carries and vehicles' looks | Sent to a player's game when it comes to show the player or vehicle, not to everyone at once | Nothing |
| [`Fight.SetWeaponLoudness`](ref:function/Fight.SetWeaponLoudness), [`Fight.GetWeaponLoudness`](ref:function/Fight.GetWeaponLoudness) | New: how far a weapon's shot is heard, which is how far its shooter stays shown through walls | Use it for a silenced weapon or a loud one ([Visibility](visibility.md)) |

## What protocol 29 adds

Every game speaks protocol 29 now: players need a game build of protocol 29.

### Plates, dirt and engine locks

A vehicle's number plate, its dirt and an engine lock, the same in every player's game and set
by resources (see [Vehicles](vehicles.md#plates)). Nothing renamed; nothing you have stops
working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`vehicle:GetPlate()`](ref:method/Vehicle:GetPlate), [`vehicle:SetPlate(text)`](ref:method/Vehicle:SetPlate) | New: the plate the server holds, and a resource's own for every game | Use them instead of setting the plate in one player's game with a native |
| [`Vehicle.OnPlateChanged`](ref:hook/Vehicle.OnPlateChanged) | New: a car's plate became known or changed | Wait for it when you need a new car's plate |
| [`vehicle:GetDirt()`](ref:method/Vehicle:GetDirt), [`vehicle:SetDirt(level)`](ref:method/Vehicle:SetDirt) | New: the dirt every game shows, 0 to 1; 0 also washes the car | Use them instead of the dirt natives in one player's game |
| [`vehicle:IsEngineLocked()`](ref:method/Vehicle:IsEngineLocked), [`vehicle:SetEngineLocked(locked)`](ref:method/Vehicle:SetEngineLocked) | New: an engine that stays off for everyone until unlocked | Use it for keys and fuel instead of stopping the engine every frame |
| [`vehicle:SetEngineOn(true)`](ref:method/Vehicle:SetEngineOn) | Answers `false, 'engine-locked'` on a locked engine | Handle the new reason where you start engines |
| Players' games | A car's dirt and plate are the server's in every game, also a street car's | Nothing |

### Your own textures

A resource can stream single textures as `.dds` files and show one wherever the game names another
of its textures, in every player's game ([Textures](custom-assets.md#textures)). The files are
checked and downloaded; players' games do not put them in yet, until that is proven in the game.
Nothing renamed; nothing you have changes.

| Where | What changed | What you do |
| --- | --- | --- |
| [`Textures.Replace`](ref:function/Textures.Replace), [`Textures.Restore`](ref:function/Textures.Restore), [`Textures.GetReplacements`](ref:function/Textures.GetReplacements) | New: which of the game's textures show a streamed one | Nothing, unless you want your own |

## What protocol 28 adds

### A ped's turn and ride

[`ped:TurnTo(heading)`](ref:method/Ped:TurnTo) turns a ped on the spot, and
[`ped:RideWith(player)`](ref:method/Ped:RideWith) has it go with a player, on foot and in the
vehicle they are in. One change to what you have:
[`entity:SetPosition`](ref:method/Entity:SetPosition) on a ped that wanders, goes somewhere or
follows now ends that order, and the ped stands where it was put. Give the order again after
`SetPosition` if it should go on.

### Peds' skins

Skins on shared peds: a ped a resource made can wear a skin, as a player does, and every player
sees it dressed the same. Nothing renamed, nothing you have changes.

| Where | What changed | What you do |
| --- | --- | --- |
| [`ped:SetSkin`](ref:method/Ped:SetSkin), [`ped:GetSkin`](ref:method/Ped:GetSkin), [`ped:ClearSkin`](ref:method/Ped:ClearSkin) | New: a skin of the ped's own model, its pieces and colours, kept by the server and worn in every game | Use it where you dressed a ped with natives in one player's game ([Skins](peds-and-objects.md#skins)) |

### Invincible and frozen players

A player's invincible and frozen state, held by the server. Nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`player:SetInvincible`](ref:method/Player:SetInvincible), [`player:IsInvincible`](ref:method/Player:IsInvincible) | New: the server refuses all harm to them and their game takes none; kept through respawns, skin changes and reconnects | A resource that ran `player.Native.Entity.SET_ENTITY_INVINCIBLE` (or `SET_PLAYER_INVINCIBLE`) on each spawn calls `player:SetInvincible(true)` once instead: the native alone did not stop the server's referee |
| [`player:SetFrozen`](ref:method/Player:SetFrozen), [`player:IsFrozen`](ref:method/Player:IsFrozen) | New: their game holds them in place, and the vehicle they drive | A resource that ran `player.Native.Entity.FREEZE_ENTITY_POSITION` on each spawn calls `player:SetFrozen(true)` once instead |

## What protocol 27 adds

Protocol 27 brings more of what every game shows under the server: armour, attribute ranks,
carries, spectators, seats, phones, emergency vehicles, the game's own money and its map parts
and scenery objects, photos of a player's game, and players held while they join. Almost all of
it is new; the changes to what you have are armour, which now takes part of each hit, and a
kick, which now shows the player its reason. Nothing renamed.

### Armour

A player's armour is the server's, as their health is, and so is a shared ped's. Every hit,
explosion and fire the server deals takes the armour first, until it is empty, and the rest comes
off the health; the games are set to the server's armour after each hit. Nothing renamed; nothing
you have stops working, but an armoured player or ped now loses less health to the same hit.

| Where | What changed | What you do |
| --- | --- | --- |
| [`player:GetArmour`](ref:method/Player:GetArmour) | The armour the server keeps: hits lower it (before, what a resource set, until a death) | Nothing |
| [`Player.OnDamaged`](ref:hook/Player.OnDamaged) | [`PlayerHit`](ref:shape/PlayerHit) has `armourDamage` and `armour`; `damage` is the health taken, what the armour did not take | Read `armour` and `armourDamage` where you show or log damage ([Damage and deaths](fights.md#damage-and-deaths)) |
| [`ped:GetArmour`](ref:method/Ped:GetArmour) | Hits lower it, and a death takes it (before, hits left it alone) | Nothing |
| [`Ped.OnDamaged`](ref:hook/Ped.OnDamaged) | [`PedHit`](ref:shape/PedHit) has `armourDamage` and `armour`; `damage` is the health taken | Read them where you show or log a ped's damage |

### Money the game hands out

[`money_from_game`](ref:setting/money_from_game) takes `log` and `spend` besides `on` and `off`, and
is `log` when `server.toml` does not set it. `log` changes no balance: money the game hands out
counts as before, and the server's log says when no resource agreed to it. With `spend` such money
counts only when a handler of [`Player.OnMoneyChanging`](ref:hook/Player.OnMoneyChanging) returns
`true`.

| Where | What changed | What you do |
| --- | --- | --- |
| [`Player.OnMoneyChanging`](ref:hook/Player.OnMoneyChanging) | Returning `true` now means your resource agrees; before, it meant nothing | Return `true` for the game's own money your resource wants to count ([Money](money.md)) |

### Emergency vehicles

Emergency vehicles. A resource can mark a shared vehicle as one the game's traffic gives way to,
in every player's game. Nothing renamed; nothing you have stops working.

| Where | What is new | What you do |
| --- | --- | --- |
| [`vehicle:SetEmergency`](ref:method/Vehicle:SetEmergency), [`vehicle:IsEmergency`](ref:method/Vehicle:IsEmergency) | New: traffic pulls over or stops for the vehicle as for a car with its siren on, kept by the server | Nothing, unless you want it ([Emergency vehicles](vehicles.md#emergency-vehicles)) |

### Attribute ranks

Attribute ranks. A resource can set the ranks of a player's character attributes, and each server
keeps its own for each portal account ([Attribute ranks](players.md#attribute-ranks)). Nothing
renamed; nothing you have stops working.

| Where | What is new | What you do |
| --- | --- | --- |
| [`player:SetAttributeRank`](ref:method/Player:SetAttributeRank), [`GetAttributeRank`](ref:method/Player:GetAttributeRank), [`ClearAttributeRank`](ref:method/Player:ClearAttributeRank) | New: a rank from 0 to 100 for one of the character's attributes, by the game's number for it (0 to 40), kept by this server and put on the character at every join, spawn and skin | Use them instead of calling `SET_ATTRIBUTE_BASE_RANK` in the player's game, which no server keeps |

### Carrying another player

Carrying another player. A resource makes one player pick another up with the game's own carry,
and every game shows it. Nothing renamed; nothing you have stops working.

| Where | What is new | What you do |
| --- | --- | --- |
| [`player:Carry`](ref:method/Player:Carry), [`player:Drop`](ref:method/Player:Drop), [`player:GetCarrier`](ref:method/Player:GetCarrier), [`player:GetCarried`](ref:method/Player:GetCarried) | The server checks and keeps who carries whom and tells every game | Nothing, unless you want carries ([Carrying another player](players.md#carrying-another-player)) |
| [`Player.OnCarried`](ref:hook/Player.OnCarried), [`Player.OnCarryEnded`](ref:hook/Player.OnCarryEnded) | New hooks: a carry started, a carry ended and why | Nothing |
| [`'in-vehicle'`](ref:reason/in-vehicle) | A new reason: the player sits in a vehicle | Nothing |

### Spectating

Spectators kept by the server. Nothing you have stops working.

| Where | What is new | What you do |
| --- | --- | --- |
| [`player:Spectate`](ref:method/Player:Spectate), [`StopSpectating`](ref:method/Player:StopSpectating), [`IsSpectating`](ref:method/Player:IsSpectating) | A player's game watches a place, another player or an entity from a camera the server places, while their body stays parked; what they are sent follows the camera, and nothing near their body is put on their game | Use them instead of a camera of your own in the player's game ([Spectating](players.md#spectating)) |

### Seated players

Players who sit are seen sitting. A player's game tells the server when they settle on a seat of
the game's (a bench, a chair) and when they get up, and every other game sits that player's
stand-in on the same seat ([What every game sees of the others](players.md#what-every-game-sees-of-the-others)).
Nothing in the script API changed; nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| Players' games | A sitting player's stand-in sits on their seat instead of floating over it | Nothing |

### Photos and profile names

Photos of a player's game, and the names every server gets. Nothing renamed; nothing you have
stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`player:TakePhoto`](ref:method/Player:TakePhoto) | New: a photo of the player's game as a PNG, if the player allows it | Use it where your server needs to see a player's screen ([Screenshots of players](captures.md)) |
| [`player:GetProfile`](ref:method/Player:GetProfile) | `avatar`, `username` and `nickname` are always shared: a player can no longer refuse them | Nothing; code that handled their refusal still works, it is no longer needed |

### Letting players in

Letting players in. Resources can hold a connecting player before they have a seat (a check, a
queue) with their own words over the loading screen, and refuse them with their own text
([Letting players in](joining.md)). A kick now shows its reason. Nothing you have stops
working: without a handler of `Player.OnConnecting`, players join as before.

| Where | What changed | What you do |
| --- | --- | --- |
| [`Player.OnConnecting`](ref:hook/Player.OnConnecting), [`Player.OnConnectingEnded`](ref:hook/Player.OnConnectingEnded) | New hooks: the first asks before a player has a seat, the second tells how a wait you held or refused ended | Use them for your own bans, whitelists and queues |
| [`Arrival`](ref:class/Arrival), [`Player.GetArrivals`](ref:function/Player.GetArrivals) | New: the player while they connect, with `Hold`, `SetMessage`, `Allow` and `Refuse` | Nothing, unless you hold or refuse players |
| [`'full'`](ref:reason/full) | A new reason word, from `arrival:Hold` and `arrival:Allow` | Nothing |
| [`player:Kick`](ref:method/Player:Kick) | The player is shown the reason: `You were removed from this server: <reason>` (before, a general sentence) | Check that your kick reasons read well to the player |
| `set sv_connecting_max` | New setting: the most players held at once, 128 when not set | Nothing, unless your queue holds more |

### The game's own money

A player's game shows the server's cash and bank as its own money: its HUD and its shops read
what the server keeps. What the game changes by itself (money it hands out or takes) is reported to the server, which takes it or gives the game its
balance back. Nothing renamed; nothing you have stops working.

| Where | What changed | What you do |
| --- | --- | --- |
| [`player:SetCash`](ref:method/Player:SetCash), [`player:SetBank`](ref:method/Player:SetBank) | The player's game shows the new balance as its own money | Nothing |
| [`Player.OnMoneyChanging`](ref:hook/Player.OnMoneyChanging) | Now asked whenever the player's game changes their money by itself; return `false` to refuse it | Refuse what your server's economy does not allow |

### Phone models

| Where | What is new | What you do |
| --- | --- | --- |
| [`phone:SetModel`](ref:method/PlayerPhone:SetModel), [`phone:GetModel`](ref:method/PlayerPhone:GetModel), [`Phone.GetModels`](ref:function/Phone.GetModels) | The phone a player takes out, kept by the server and seen by every player | Nothing, unless you want one ([Which phone the player holds](phone.md#which-phone-the-player-holds)) |

### Map parts and scenery objects

| Where | What is new | What you do |
| --- | --- | --- |
| [`Map.SetPartShown`](ref:function/Map.SetPartShown), [`Map.ResetPart`](ref:function/Map.ResetPart), [`Map.GetPartShown`](ref:function/Map.GetPartShown) | Shows or hides one of the game's map parts for every player, given back when the resource stops | Nothing |
| [`Map.HideObject`](ref:function/Map.HideObject), [`Map.ShowObject`](ref:function/Map.ShowObject), [`Map.IsObjectHidden`](ref:function/Map.IsObjectHidden) | Hides one of the game's own scenery objects for every player, given back when the resource stops | Nothing |

## What protocol 26 adds

The main world's weather and time, when the server's owner allows it. With
[`resources_set_weather_time = true`](ref:setting/resources_set_weather_time) in `server.toml`,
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

## Explosions respect walls

Not a protocol change, but one your game modes may notice. An explosion no longer hurts a player
an occluder box shields from its centre: a box of the owner's (`[visibility.occluders.<name>]` in `server.toml`) or of a
resource ([`Occluder`](ref:class/Occluder)). Before, every player within the blast's radius was
hurt, whatever stood between. Without boxes nothing changes, and the owner's
[`hit_cover off`](ref:setting/hit_cover) brings back the old behaviour. On doubt the explosion
hits. See [Visibility](visibility.md).

## What protocol 25 adds

Structs and GUIDs for natives. A native that takes a struct gets a
[`Native.Struct`](ref:function/Native.Struct), placed where the game places its own; a native
that takes a weapon's GUID gets the handle [`Native.Out('guid')`](ref:function/Native.Out) gave.
Natives that were refused only because a script could not give them that now run, and some
others are now refused. Nothing renamed; nothing you
have stops working unless it called one of the natives now refused.

| Where | What changed | What you do |
| --- | --- | --- |
| [`Native.Struct`](ref:function/Native.Struct) | New: a struct to fill with `Set` and read with `Get`; an awaited call updates it | Use it where a native's reference says a parameter takes a struct ([Structs](natives.md#structs)) |
| [`Native.Out`](ref:function/Native.Out) | The kind `'guid'`: a handle for a weapon's GUID | Give the handle to a native whose parameter is `InventoryGuid*` |
| Now callable | `TASK_FOLLOW_NAV_MESH_TO_COORD`, `ATTACH_ENTITY_TO_ENTITY_PHYSICALLY`, `_CONSTRAIN_ENTITY_TO_ENTITY`, `_REPORT_PED_CRIME_WITH_ID`, `REPORT_CRIME`, `_MAKE_PED_REPORT_CRIME`, `_CREATE_SCRIPT_AREA`, `_SET_SCRIPT_AREA_SHAPE`, `GIVE_PLAYER_RAGDOLL_CONTROL`, `_GET_RANDOM_POINT_NEAR_COORDS`, `_STRING_TO_TEXT_LABEL` | Give them a `Native.Struct` as their reference says |
| Retyped parameters | `_GET_WANTED_INCIDENT_INFO`'s `outInfo` (was `Any`, now a struct); `_CAN_PED_EQUIP_WEAPON_GUID`'s and `_RELOAD_PED_WEAPON_BY_GUID`'s `guid` and `_GET_PED_EQUIPPED_WEAPON_GUID`'s `outGuid` (were `Any`, now `InventoryGuid*`); `_STRING_TO_TEXT_LABEL`'s `text` (now a string) | A number there was never valid; give a struct or a GUID's handle |
| Limits | `_STRING_TO_TEXT_LABEL`'s `bufferSize` is 1 to 512 | Nothing, unless you gave more |
| Now refused | 23 natives: the `_ANIMSCRIPT_` setters and `_ANIMSCRIPT_APPLY_ENTITY_ANIM_PARAM`, ten `_PLAY_HUD_MESSAGE_` natives, `_MODIFY_MARKER`, `_EVALUATE_NODE_TRANSFORMS`, `_PARSEDDATA_GET_SUBNODES`, `_INVENTORY_SET_TRANSACTION_ITEM_COLLECTION_INFO`, `START_NEW_SCRIPT_WITH_NAME_HASH`, `_SET_ENTITY_WEAPON_STORAGE` | They are not available to resources; remove the calls |
| Strings for pointers | A string given for a pointer parameter (`Any*`, `int*` and the others) is refused: no native reads its pointer as text | Give a `Native.Struct` or `Native.Out(kind)`; text goes only to `ScriptString` and `const char*` parameters ([Arguments and results](natives.md#arguments-and-results)) |
| Values the game reads through | 34 parameters of 31 natives that took a number were buffers the game reads or writes: `_CREATE_LOCALIZED_TEXT`'s `args`, the `_CREATE_PED_` creators' `any6`, `_SET_ENTITY_OWNER`'s `owner`, `_TAG_GET_TRANSFORM`'s and `_GET_OBJECT_EFFECT_PARAM_`'s outputs and others (each is `Any*`, `int*` or `float*` in its reference now) | A number there is refused; give `nil`, `Native.Out(kind)` or a `Native.Struct` |
| Now refused | 6 more: `_EVENTS_UI_NOTIFY_FIELD_CHANGED`, `_EVENTS_UI_NOTIFY_FIELD_CHANGED_BY_HASH`, `_INVOKE_SCRIPT_THREAD_METHOD`, `_SET_ENTITY_RENDER_TARGETS`, `_SUBMIT_SCRIPT_EVENT_TO_THREAD`, `_FIND_SCRIPT_HANDLER_THREADS` | They are not available to resources; remove the calls |
| Now refused | 32 more: 11 natives that take a callback (`_ADD_CONVERSATION_CALLBACK`, the `_ADD_RADIO_` and `_ADD_SCRIPTED_MUSIC_` callback natives, `_REGISTER_ENTITY_EVENT_HANDLER` and its `_DEFERRED` form, `_REGISTER_INTERACTION_CALLBACK`, `_REGISTER_TRACKED_CALLBACK`) and 21 that take a game object (`INVENTORY_COMPARE_GUIDS` and 14 `_INVENTORY_` item requests, `_REGISTER_OBJECT`, `_GET_AREA_DATA_CUSTOM_STRUCT`, `_GET_AREA_DATA_STRUCT_FROM_ARRAY`, `_GET_FIXTURE_ROBBERY_INFO`, `_SET_FIXTURE_ROBBERY_INFO`, `_ADD_PLAYER_INTERACTIVE_FOCUS_AREA_ON_ENTITY`); `_CREATE_MARKER` is the framework's only (use the markers API) | They are not available to resources; remove the calls |
| Limits | `IS_VEHICLE_TYRE_BURST`, `SET_VEHICLE_TYRE_BURST` and `SET_VEHICLE_TYRE_FIXED` take a wheel from 0 to 7 (`wheelIndex`); `SET_VEHICLE_DIRT_LEVEL` takes a level from 0.0 to 1.0 | Any other value is an error now |
| Renamed parameters | `WASH_DECALS_FROM_VEHICLE` `washAmount`, `_SET_VEHICLE_CAN_START_ENGINE` `canStart`, `HAS_OBJECT_BEEN_BROKEN` `includeNotSetUp` | Names only; the values are as before |
| Now refused | 37 more: the `_REGISTER_ON_DOOR_` and `_REGISTER_ON_ANY_DOOR_EVENT` callbacks, seven `_REGISTER_INTERACTION_` callbacks, the two `_REGISTER_PERSCHAR_OUTFIT_` callbacks, the three `_TAG_` scope callbacks, `_SET_ACTIVITY_CALLBACK`, `_SET_INSTANCE_CALLBACK`, `_SET_RUNNING_SCRIPT_CALLBACK`, `_SET_THIS_SCRIPT_STATE_CALLBACK`, `_REGISTER_GAMEMODE_CALLBACK`, the two `_REGISTER_LAW_RECORD_` callbacks, `_REGISTER_GOAL_CONTEXT_CALLBACKS`, `_REGISTER_SCRIPT_EVENT_HANDLER`, `_REGISTER_SCRIPT_TIMER`, `_SYNC_TRY_REGISTER_SCREENSHOT_CALLBACK`, the three save data registrations, `_INVENTORY_LISTENER_CREATE`, `_INVENTORY_SET_ITEM_CHANGED_CALLBACK`, `_INVENTORY_SET_TRANSFER_CALLBACK`, `_ADD_LISTENER_TO_PED_BLACKBOARD_KEY`, `_SERIALIZE_SCRIPT_OBJECT`, `SETTIMERA` | They are not available to resources; remove the calls |
| Rotation orders | `ATTACH_ENTITY_TO_ENTITY`'s last parameter is `rotationOrder` (was `vertexIndex`), and `_ATTACH_VOLUME_TO_ENTITY`'s `p8` and `CREATE_PICKUP_ROTATE`'s `i5` are `rotationOrder` too; each takes 0 to 5 | Any other value is an error now. Pass 2, as the game's own scripts do |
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
| `server.toml` | [`sv_maxclients`](ref:command/sv_maxclients) is 1 to 2048 | Nothing, unless you want more slots or a single one |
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
`server.toml` that a resource may change for one player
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
| Console | `set` of a line read at start only (the license key, the endpoint, the blocked names) | Refused, with a note to change `server.toml` and restart | Nothing |
| Server program | `romevi-server inspect --name <x>` (the option did nothing) | Refused | Leave the option out |
| Protocol | 18: the server's orders to a game (spawn, teleport, damage, the time and weather...) as named messages | 19: each order in a typed form of its own | Nothing in a resource. Players need a game build of protocol 19 |
| Protocol | A game tolerated an older server | Only a game and a server of the same protocol talk | Nothing |
| Reference | Schema 2, with a list of events | Schema 3: no events | Tools: see [below](#for-tools-that-read-the-reference) |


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

## Names over heads are gone

The game no longer draws the names of the nearest other players over their heads, and the
`name_plates` switch went with them. The natives that built them stay, so a resource draws its
own: an in-game function finds where a player's head is on the screen and sends it to the
resource's [page](pages.md), which shows the name there.

```lua
local tags = InGameFunction(function()
    local others = {}
    Server.OnMessage(function(list) others = list end)
    while true do
        local shown = {}
        for _, other in ipairs(others) do
            local ped = other.ped -- nil while this game does not show that player
            if ped and Native.Entity.IS_ENTITY_ON_SCREEN(ped)
                and not Native.Entity.IS_ENTITY_OCCLUDED(ped) then
                local head = Native.Entity.GET_ENTITY_COORDS(ped, false) + Vector3(0, 0, 1.1)
                local on, x, y = Native.Graphics.GET_SCREEN_COORD_FROM_WORLD_COORD(
                    head, Native.Out('float'), Native.Out('float'))
                if on then shown[#shown + 1] = { name = other.name, x = x, y = y } end
            end
        end
        Nui.Send({ tags = shown }) -- x and y are shares of the screen, 0 to 1
        Thread.Wait(100)
    end
end)

local running = {}

Player.OnSpawned(function(player)
    if not running[player] then running[player] = tags:Run(player) end
end)

Player.OnLeft(function(player)
    running[player] = nil
end)

Timer.Every(1000, function()
    for player, task in pairs(running) do
        local list = {}
        for _, other in pairs(Player.All()) do
            if other ~= player then list[#list + 1] = { ped = other, name = other.Name } end
        end
        task:Send(list)
    end
end)
```

A `Player` sent to the game arrives as the ped that game shows for them, so the list is sent
again every second for players who come into range. Keep the distance, the number of names and
how often the page is told to what your server needs.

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

## Game systems belong to the resource that set them

[`player:SetGameSystem`](ref:method/Player:SetGameSystem) now sets a rule of your resource's,
and [`bucket:SetGameSystem`](ref:method/Bucket:SetGameSystem) sets one for a whole routing
bucket ([Game systems per player and bucket](game-systems.md)).

| Before | Now | What you do |
| --- | --- | --- |
| The last call won, whichever resource made it | Still the later call wins, but each resource's rule is kept: when the winner takes it back or stops, the other's counts again | Nothing |
| `nil` gave the name back to the owner's setting | `nil` takes your resource's rule back; another resource's rule, or the bucket's, may still hold | Nothing, unless you used `nil` to undo another resource's setting: that resource takes its own back now |
| A resource that stopped left what it set | Every rule a resource set goes when it stops | Drop code that gave settings back on stop; it does no harm |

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
`permissions.toml`:

```toml
[permissions.resource.my-admin]
allow = [
    "command.sv_hostname",
    "command.set",
]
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
  [`ref:command/sv_maxclients`](ref:command/sv_maxclients) cover the console and
  resources (their `contexts`), and [`ref:setting/voice_radius`](ref:setting/voice_radius) says
  `"console": "set"`.
- **`defined_in`** says where an entry is described in the server's source. Some of those
  places changed in this build: show it as a location, never use it as a key.
