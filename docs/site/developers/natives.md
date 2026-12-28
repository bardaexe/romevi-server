---
title: Natives
description: The game's own script functions, by domain, called in an in-game function or from the server through a player, and the rules for names, arguments, results and handles.
audience: developers
order: 14
section: In players' games
---

# Natives

Natives are the game's own script functions: `GET_ENTITY_HEALTH`, `SET_ENTITY_VISIBLE` and 6,829
in all in the supported build. ROME VI's classes cover what the server keeps and decides; natives
are everything else the game can do, called by the game's names. A native always runs in one
player's game, never on the server.

## The form

```text
Native.<Domain>.<NAME>(arguments)                  -- in an in-game function: runs in that game, now
player.Native.<Domain>.<NAME>(arguments)           -- on the server: runs in that player's game
player.Native.Await.<Domain>.<NAME>(arguments)     -- on the server: runs there and waits for the result
```

One native has one name and one domain. There is no other way to call one: no global per native,
no second spelling, no call by hash, no function that takes the name as a string.

```lua
Player.OnSpawned(function(player)
    player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
    local health = player.Native.Await.Entity.GET_ENTITY_HEALTH(player)
    print(player.Name, 'has', health, 'health in their game')
end)
```

## Domains

A domain is one of the game's namespaces, written with its first letter in upper case and the rest
in lower case. There are 58, with the number of natives in each:

`Aicoverpoint` (1), `Aitransport` (15), `Animscene` (4), `Animscript` (22), `Attribute` (3),
`Audio` (307), `Builtin` (2), `Cam` (137), `Camera` (46), `Clock` (41), `Collectable` (43),
`Databinding` (20), `Datafile` (17), `Debug` (11), `Decorator` (17), `Dlc` (2), `Entity` (407),
`Event` (35), `Fire` (18), `Flock` (4), `Graphics` (256), `Hud` (191), `Ik` (4), `Interior` (29),
`Inventory` (98), `Itemdatabase` (81), `Itemset` (7), `Law` (115), `Localization` (1), `Map` (45),
`Misc` (714), `Mobile` (22), `Network` (101), `Object` (182), `Pad` (23), `Path` (29),
`Pathfind` (70), `Ped` (919), `Perschar` (63), `Physics` (28), `Player` (616), `Population` (40),
`Propset` (7), `Script` (262), `Shapetest` (13), `Stats` (99), `Streaming` (130), `System` (4),
`Task` (533), `Txd` (10), `Uiapps` (9), `Uievents` (18), `Uilog` (6), `Unlock` (7),
`Vehicle` (729), `Volume` (40), `Water` (11), `Weapon` (165).

The reference lists every native under its domain. `Native.Ped` (the game's functions about peds)
and [`Ped`](ref:class/Ped) (ROME VI's class of shared peds) are different things; `Native.` in
front always tells them apart.

## Names

- The name is the one name the reference gives the native, exactly: upper case, underscores.
  `Native.Ped.SET_PED_ARMOUR`.
- A name that starts with `_` is one ROME VI proposes for a native whose real name is not proven
  yet (4,926 of them today). The underscore is part of the name. When a name is proven, the old
  name stops working, and the release notes list it; the old name stays findable in search.
- A native's older names (aliases) are for search only. They cannot be called.
- A native without a name cannot be called (none today: the last were given names that say what
  they do, and their reference entries say `traced-descriptive`). Some are not available to
  resources: each one's reference entry says so.
- A name that is built at run time is indexed, and what that gives is called as usual:
  `Native.Ped[name]` in an in-game function, `player.Native.Ped[name]` on the server.
- A wrong name is an error that helps: `Native.Ped has no SET_PED_ARMOR. Did you mean
  SET_PED_ARMOUR?`, or `GET_ENTITY_COORDS is in Native.Entity`.
- **These are GTA VI's natives.** Many share a name with an older game's, and some of those take
  other arguments or do not exist here. ROME VI never maps another game's name or hash to one of
  GTA VI's. Look each native up in the reference, for example
  [`GET_ENTITY_COORDS`](ref:native/GET_ENTITY_COORDS).

**How sure a name is.** Each native's reference entry says, in one word, how sure its name and
signature are: [`GET_ENTITY_HEALTH`](ref:native/GET_ENTITY_HEALTH) is `traced`,
[`DISABLE_CONTROL_ACTION`](ref:native/DISABLE_CONTROL_ACTION) `verified-high`,
[`CLEAR_PED_BLOOD_DAMAGE`](ref:native/CLEAR_PED_BLOOD_DAMAGE) `corroborated`, and so on; `traced`
and `verified-high` are the surest. 820 natives are fully documented; the rest have their
signature only. Parameter names such as `p1` and the type `Any` mean nobody knows more yet.

## Arguments and results

By the type the reference gives each parameter:

| The native's type | Give it | It returns |
| --- | --- | --- |
| `int`, `float` | A number. | A number. |
| `BOOL` | A boolean. | A boolean. |
| `Hash`, `Hash32` | The 32-bit hash, or the name (hashed as [`Hash.Of`](ref:function/Hash.Of)). | The hash. |
| `Hash64` named `modelKey` | The model's 64-bit key, or its name (as [`Hash.Model`](ref:function/Hash.Model)). | The key. |
| Any other `Hash64` | The 64-bit number a native returned or the reference lists. | The number. |
| `ScriptString` | A string (up to 4,096 bytes, no NUL character). The game gets it as its own script string. | `true` when the game made one (the text stays in the game). |
| `const char*` | A string (up to 4,096 bytes, no NUL character). The game gets the plain characters and a zero byte. | (No native returns one.) |
| `Vector3` | A `Vector3` (three numbers in a row are accepted too). | A `Vector3`. |
| `Entity`, `Ped`, `Vehicle`, `Object`, `Pickup` | A handle of that game, or an API object: a `Player`, `Ped`, `Vehicle`, `Object` or `Pickup`. | A handle of that game. |
| `Cam`, `Blip`, `Volume`, `Prompt`, `Interior`, `ScrHandle` and the game's other handles | What an earlier native returned. | The handle. |
| `Any` | A number or a boolean, never text. | A number. |
| A pointer (`int*`, `Vector3*`, `Any*`...) | `Native.Out(kind)`, a [`Native.Struct`](#structs), or a handle where the native reads one through the pointer (`InventoryGuid*`, `Entity*`). Never a string. | What the native wrote, after its own result; a struct comes back filled. |
| `void` | | Nothing. |

Text is handed to the game in the form the game's own scripts use, so
`Native.Misc.GET_HASH_KEY('adder')` works as written. The natives that read text say so in their type: `ScriptString` or
`const char*`. Nothing else takes a string but a `Hash` and a `modelKey`, where it is a name. For an
`Any` give a number (for a name its hash, [`Hash.Of`](ref:function/Hash.Of)); for a pointer
parameter (`Any*` included) a [`Native.Struct`](#structs) or `Native.Out(kind)`. A string there is
refused with an error that names the argument.

A 64-bit value is taken as the game gave it: a key or a handle made up or put together by a script
is refused when it cannot be one of the game's. The error says what to give instead.

**Angles are radians.** The game's natives give and take headings and rotations in radians; only a
camera's field of view is in degrees. Everything else in ROME VI (`player:GetHeading`,
`entity:SetRotation`, `player:Spawn`...) is in degrees, so convert at the native: `math.rad(90)` for
what you give, `math.deg(result)` for what you get. A parameter whose name ends in `Radians` says so
itself.

**Handles.** What a native returns for an entity is that game's own handle for it: an opaque value
that means something only in that one player's game, and only while the entity lives. It can be
given back to natives of the same game. It is not an API object, it is not an id, and it is not
valid in another player's game. A handle compares with `==` and works as a table key.

**GUIDs.** Some natives name a weapon (or another inventory item) by its 16-byte GUID, and take
its address: the parameter's type is `InventoryGuid*`. A GUID is a handle too: get it with
`Native.Out('guid')` from a native that writes one, and give that handle to a native that reads
one. Like any handle it means something only in the game it came from.

```lua
Command.Register('fillclip', function(player)
    if not player then return end
    local has, weapon = player.Native.Await.Weapon._GET_CURRENT_PED_WEAPON_GUID(player, Native.Out('guid'))
    if has then
        player.Native.Weapon.SET_AMMO_IN_CLIP(player, weapon, 12)
    end
end)
```

**Handles a native takes and clears.** `DELETE_ENTITY`, `REMOVE_BLIP` and others read a handle
through a pointer and then clear it. For an `Entity*`, give the handle itself. For an `int*` whose
reference says how many bytes you may fill, give the number in a [`Native.Struct`](#structs);
`Native.Out` gives such a native a zero.

```lua
Command.Register('mark', function(player)
    if not player then return end
    local blip = player.Native.Await.Map.BLIP_ADD_FOR_COORDS(0x1857A152, player:GetPosition())
    Thread.Wait(5000)
    player.Native.Hud.REMOVE_BLIP(Native.Struct(4):Set(0, 'int', blip))
end)
```

**API objects as arguments.** A [`Vehicle`](ref:class/Vehicle), [`Ped`](ref:class/Ped),
[`Object`](ref:class/Object) or [`Pickup`](ref:class/Pickup) given to a native arrives as that
game's entity for the shared one. A [`Player`](ref:class/Player) arrives as that player's ped in
the target game: their own ped in their own game, the ped the game shows for them in someone
else's. If the game does not have the thing (out of range, another bucket), the call is not made:
the sending form drops it with a line in the game's debug log, the awaiting form raises.

**[`Native.Out(kind?)`](ref:function/Native.Out)** stands in for a parameter the native writes
into. `kind` is `'int'` (the default), `'float'`, `'bool'`, `'vector3'`, `'entity'` (a handle
comes back), `'guid'` (a handle too, for a GUID), or a number of 8-byte cells from 1 to 32 (a list of whole numbers comes back). What
was written comes back after the native's own result, in the order of the parameters.

```lua
Command.Register('group', function(player)
    if not player then return end
    local made, hash = player.Native.Await.Ped.ADD_RELATIONSHIP_GROUP('MY_GROUP', Native.Out('int'))
    print('made in their game:', made, 'with the hash', hash)
end)
```

This makes a group in one game only; for groups every game shares, use
[`RelationshipGroup`](ref:class/RelationshipGroup).

## Flags and fixed values

Many natives take a number that stands for something: a ped flag, a kind of damage, how to get into
a car. The [lists of values](/natives/values) have those numbers with the game's own names (a list
says so when a name is ours), and a native's page links the list of each of its parameters. There
are three kinds of list:

- **One value.** Give one number of the list. [`SET_PED_CONFIG_FLAG`](ref:native/SET_PED_CONFIG_FLAG)
  takes one of the [ped config flags](/catalog/ped_flags).
- **Flags together.** The parameter is a set of switches, one per bit, and the list gives each bit
  its value. Join the ones you want with `|`; `0` is none.
- **A name.** Give the name as a string, as the [controls](/natives/values/controls) are.

Bullets and explosions do not hurt this player: bits 0 and 2 of the
[entity proofs](/natives/values/entity-proofs), whose values are 1 and 4.

```lua
local bullets = 1     -- bit 0: 1 << 0
local explosions = 4  -- bit 2: 1 << 2

local protect = InGameFunction(function()
    Native.Entity.SET_ENTITY_PROOFS(Native.Player.PLAYER_PED_ID(), bullets | explosions, false)
end)

Command.Register('protect', function(player)
    if player then protect:Run(player) end
end)
```

To see whether a flag is in a number you were given, test it with `&`: `flags & explosions ~= 0`.

Each name in a list is marked by how it is known. **Proven**: the game's own data holds the name.
**Concluded**: a name that fits what the data holds, not certain. A value with neither is one the
game has and whose meaning is not known yet. Where a parameter's list itself is not known, the
native's page shows the numbers the game's own scripts give it. The editor extension offers the
names while you write the argument.

## Structs

Some natives take a struct: a block of fields they read, or fill. The game's script structs
start with an 8-byte header at offset 0 (the struct's class) and have their fields from offset
8; vectors take 16 bytes. **[`Native.Struct(size, class?)`](ref:function/Native.Struct)** makes
one, `size` bytes long with the header, 1 to 512. Give it in place of the parameter.

- `struct:Set(offset, kind, value)` sets a field and returns the struct, so sets chain.
- `struct:Get(offset, kind)` reads one: as you set it, or as the game left it after an awaited
  call (and after any call in an in-game function). Before that it is zero.
- `struct.Size` is its size.
- The kinds: `'int'`, `'float'`, `'bool'` (4 bytes each), `'byte'`, `'hash'` (4 bytes; a name
  or a number), `'int64'`, `'vector3'` (12 bytes, a `Vector3`), `'entity'` (16 bytes: a handle
  or an API object in, a handle out) and `'string'` (the text and a zero byte).

An awaited call updates the struct it was given, and also returns it in the parameter's place
among the results. The sending form leaves it as it was.

```lua
Command.Register('wander', function(player)
    if not player then return end
    local point = Native.Struct(0x1C)
    if not player.Native.Await.Misc._GET_RANDOM_POINT_NEAR_COORDS(player:GetPosition(), point) then
        return
    end
    local walk = Native.Struct(0x78)
    walk:Set(0x08, 'vector3', point:Get(0x08, 'vector3'))
    walk:Set(0x18, 'float', 1.0)
    walk:Set(0x20, 'int', -1)
    player.Native.Task.TASK_FOLLOW_NAV_MESH_TO_COORD(player, walk)
end)
```

**What the reference says.** For each parameter that takes a struct, the native's reference
entry says what to give: a struct the native reads and how many bytes of it you may fill, a
struct the game only writes (give an empty one and read it), the fields that hold an address
and stay empty, and the classes the native takes. Where the fields are known, a table under the
native lists their offsets and kinds; a field whose meaning nobody has found yet is named by its
offset.

**Classes.** A few natives look at a struct's class. Where the native only checks the struct's
size, the call makes the class: give no class. Where it picks what to do by the class (the
script areas: a sphere, a box and so on), give one of the classes its reference lists:
`Native.Struct(0x70, 0xD6B16E1E)`. Any other class is refused before the call.

**What is checked.** A struct is checked against the native's layout before it is sent and again
in the game: no field past the struct's size, nothing filled where the game does not read, no
address-holding field filled, the class one of the listed ones. A mistake raises, naming the
native and the parameter. The game places the struct where its own structs live, so it reads it
as it reads a script's.

**Checked before sending.** Arguments are checked against the native's signature before anything
runs or is sent: a wrong count or a wrong type is a mistake in the script and raises at once, on
the server too, naming the parameter. Every argument is needed; none is filled in for you.

## From the server

A native runs in one player's game, so on the server it hangs off the player:
[`player.Native`](ref:property/Player.Native).

| Form | What it does | Returns |
| --- | --- | --- |
| `player.Native.Ped.NAME(...)` | Sends the call and goes on. Calls to one player arrive in the order they were made. Works anywhere, without a thread. | Nothing. |
| `player.Native.Await.Ped.NAME(...)` | Sends the call and waits, in this thread, for the game's answer. | The native's result, then what its `Native.Out` arguments got. |

```lua
Command.Register('hideme', function(player)
    if not player then return end
    player.Native.Entity.SET_ENTITY_VISIBLE(player, false)
end)
```

- The awaiting form raises when the game does not answer within 10 seconds, or the native failed
  there. If the player left, the waiting thread simply ends, with one line in the debug log.
- A resource has at most 512 calls waiting for an answer and 1024 queued; one more raises.
- A player whose game is still getting ready (they just arrived) gets the calls as soon as it is,
  in order.
- There is no call for everyone. Loop over [`Player.All()`](ref:function/Player.All):

```lua
Command.Register('cleanall', function()
    for _, player in ipairs(Player.All()) do
        player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
    end
end)
```

- On the server the global `Native` has only `Native.Out` and `Native.Struct`. `Native.Ped.NAME(...)` there is an
  error that says what to write: `natives run in a player's game: use player.Native.Ped.NAME(...),
  or call it inside an in-game function`.
- There are two forms and not one because they cost differently and fail differently, and
  because a call that returned a promise would be true in every `if`.

## In a player's game

Inside an [in-game function](in-game-functions.md) `Native.<Domain>.<NAME>(...)` calls the game
directly, in the frame, and returns the result. Nothing is sent and nothing waits. API objects
passed as the function's arguments have already arrived as handles. `Native.Out` and
`Native.Struct` work the same; a struct cannot be returned or sent to the server: send what you
read of it with `Get`.

```lua
local showHealth = InGameFunction(function()
    while true do
        local ped = Native.Player.PLAYER_PED_ID()
        Nui.Send({ health = Native.Entity.GET_ENTITY_HEALTH(ped) })
        Thread.Wait(500)
    end
end)

Player.OnSpawned(function(player)
    showHealth:Run(player)
end)
```

## Use the class when there is one

A native changes one game. What the server keeps (health, armour, weapons, positions, seats,
buckets, doors) is changed with the class's methods, so that the server knows and every game
agrees. `player.Native.Ped.SET_PED_ARMOUR(player, 100)` shows armour in one game until the
server's own value replaces it; [`player:SetArmour(100)`](ref:method/Player:SetArmour) is the
armour.

What the server already tracks needs no native either: who is online
([`Player.All()`](ref:function/Player.All)), where players are
([`player:GetPosition()`](ref:method/Player:GetPosition)), a shared vehicle's state.

A player's appearance (their model, clothes, hair, make-up and tattoos) is their skin: GTA VI
has no natives that dress a ped by numbers, and the ones it has read a person or take one piece
off in one game. See [Natives for appearance](characters.md#natives-for-appearance).

## It is not instant

From the server, a call travels to the player's game, runs on its next frame, and the answer
travels back: up to about half a second, and 10 seconds at most before the awaiting form gives up.

- Do not ask every frame. Tell the game what to do (the sending form costs one message), and ask
  only for what the server cannot know.
- For every-frame work, write an [in-game function](in-game-functions.md). It calls natives
  directly in the game, with no round trip.

## Asking a game what the server cannot know

The server has no game of its own: it knows what the games tell it, and no more. A model's size
or where a bone of a car is, the server asks of a player's game with the awaiting form, and
keeps the answer if it does not change.

A model's size is the same in every game, so one answer per model is kept for good:

```lua
local sizes = Storage.Get('sizes') or {}

-- The model's two corners as the game gives them, a minimum and a maximum; nil if not known.
local function sizeOf(player, model)
    local known = sizes[tostring(model)]
    if known then return known end
    local answer = table.pack(player.Native.Await.Misc.GET_MODEL_DIMENSIONS(
        model, Native.Out('vector3'), Native.Out('vector3')))
    -- What the two Native.Out got comes last.
    local minimum, maximum = answer[answer.n - 1], answer[answer.n]
    if not minimum then return nil end
    sizes[tostring(model)] = { minimum = minimum, maximum = maximum }
    Storage.Set('sizes', sizes)
    return sizes[tostring(model)]
end

Command.Register('size', function(player)
    if not player then return end
    local vehicle = player:GetVehicle()
    if not vehicle then return 'Not in a vehicle' end
    local size = sizeOf(player, vehicle.Model)
    return size and ('%.2f m long'):format(size.maximum.y - size.minimum.y) or 'not known'
end)
```

A bone moves with its entity, so its place is asked when it is needed, of a game that has the
entity: the one that simulates it ([`entity:GetSimulator()`](ref:method/Entity:GetSimulator)) or
any player near it. `ENTITY.GET_ENTITY_BONE_INDEX_BY_NAME(entity, boneName)` gives the bone's
index and `ENTITY.GET_WORLD_POSITION_OF_ENTITY_BONE(entity, boneIndex)` its place now; for a ped,
`PED.GET_PED_BONE_INDEX(ped, boneTag)` and `PED.GET_PED_BONE_COORDS(ped, boneTag, offset)`. The
names of this game's bones are not known yet. Where a bone matters every frame (a prompt drawn
on a car's door), ask it in the [in-game function](in-game-functions.md) that draws it, with no
round trip.

None of these natives is tried in the game yet.

## Numbers, memory and refused calls

These rules say what a native takes from a resource, and explain the errors you may see:

- **Numbers are 32 bits.** For an `int` or an `Any` the game keeps the low 32 bits and drops the
  rest (`-1` is still `-1`).
- **Model keys keep 64 bits.** A `Hash64` parameter takes the whole key, as
  [`GET_ENTITY_MODEL`](ref:native/GET_ENTITY_MODEL) and `Hash.Model(name)` give it: a Lua
  integer, often negative. Keep it an integer: through a float it loses its low bits and names
  another model, or none.
- **Outfit items keep 64 bits too.** An item for
  [`_INSERT_OUTFIT_COLLECTION_ITEM`](ref:native/_INSERT_OUTFIT_COLLECTION_ITEM) and
  [`_UPDATE_OUTFIT_COLLECTION_ITEM`](ref:native/_UPDATE_OUTFIT_COLLECTION_ITEM), and the outfit
  for [`_FORCE_APPLY_OUTFIT_FROM_COLLECTION_TO_PED`](ref:native/_FORCE_APPLY_OUTFIT_FROM_COLLECTION_TO_PED),
  is one number: the item's key in the low 32 bits and its state in the high 32. Most garments
  take the state `base`, `0x44E21C90`; with state 0 the game finds no such item. Build it with
  integer operators, which keep every bit: `(0x44E21C90 << 32) | key`.
- **An outfit request is two numbers.**
  [`_GET_APPEARANCE_OF_OUTFIT_COLLECTION`](ref:native/_GET_APPEARANCE_OF_OUTFIT_COLLECTION) gives
  back a request as two values: `request` (64 bits) and `requestPart` (32 bits). Pass both, in that
  order, to [`_HAS_OUTFIT_REQUEST_LOADED`](ref:native/_HAS_OUTFIT_REQUEST_LOADED),
  [`_APPLY_INVENTORY_ITEM_TO_PED`](ref:native/_APPLY_INVENTORY_ITEM_TO_PED) (after the ped) and
  [`_RELEASE_OUTFIT_REQUEST`](ref:native/_RELEASE_OUTFIT_REQUEST), unchanged:
  `local request, part = Native.Misc._GET_APPEARANCE_OF_OUTFIT_COLLECTION(collection)`, then
  `Native.Misc._HAS_OUTFIT_REQUEST_LOADED(request, part)`.
- **A number that points into memory in use is refused**, with an error naming the native, the
  parameter and your resource. An `int` that the native only uses as a whole number, such as a
  bone, a count or a hash, is never refused for it.
- **Pointers.** Where a native takes a pointer, give `Native.Out(kind)`, a `Native.Struct` or,
  for a GUID, its handle. Never a number. A field of a struct that holds an address stays
  empty: a struct cannot carry an address either, and what comes back never shows one.
- **A size is held to the buffer.** A size argument is at most the size of the buffer it goes with:
  [`_STRING_TO_TEXT_LABEL`](ref:native/_STRING_TO_TEXT_LABEL)'s `bufferSize` is 1 to 512, and
  anything else is refused naming the native and the value.
- **An index is held to its range.** A slot, a flag or a table entry outside its range is refused,
  naming the native and the value, and each native's reference says the range. Among them: a special ability `slot` is 0 or 1; a vehicle's
  `timeoutIndex` 0 to 3 and `windowIndex` 0 to 11; an event tracker `slot` 0 to 3 and its
  `eventType` 0 to 700; `_PED_SET_RECEIVED_EVENT`'s `event` 0 to 291; the ped, vehicle,
  scenario, transport and object flag natives' `flag` to the size of their flag set (31, 63,
  96, 127 or 255); a weapon `attachPoint` at most 63; a Bink movie at least -1; the
  `player` of `RESET_PLAYER_INPUT_GAIT` and `_RESET_PLAYER_HEALTH_RECHARGE` 0, the game's own.
  `_CLEAR_PED_MELEE_ACTION_DISABLE_FLAGS`, `_CLEAR_PED_TARGET_ACTION_DISABLE_MULTIPLE_FLAGS` and
  `_SET_PED_TARGET_ACTION_DISABLE_MASK` are not available to resources. Use the one-flag natives instead.
- **Lists in the game's own form are refused.** Natives that take a list as the game's script
  arrays hold it are not available to resources, among them the vehicle tag checks (`_DOES_VEHICLE_HAVE_ALL_TAGS`,
  `_DOES_VEHICLE_HAVE_ANY_TAG`), `_REMOVE_WEAPON_OBJECT_COMPONENTS`, the
  `_ENABLE_PED_CONVERSE_` area and volume lists and the texture dictionary requests that take a
  list. Nor are 61 natives that add to a list the caller already holds in the game's form, or
  reuse it, instead of making a new one: the vehicle and weapon item listings
  (`_GET_MOD_ITEMS_ON_VEHICLE`, `_GET_ALL_VEHICLE_TAGS`, `_GET_AMMO_TYPES_FOR_WEAPON_ITEM` and their
  kin), `_GET_RADAR_BLIPS_BY_CATEGORY`, the rope lists, the photo and inbox lists and a few
  others. Natives that only hand back a new list in that form (`GET_PED_NEARBY_VEHICLES`,
  `GET_PED_NEARBY_PEDS`) still run, but what they leave is the game's own list, which a resource
  cannot read.
- **Some natives only ROME VI calls.** A few natives are not available to resources, while ROME VI's
  own calls of them still run: a call from a server script or an in-game function fails with an
  error saying only ROME VI's framework calls it. Today those are
  `_ADD_WEAPON_OBJECT_COMPONENTS`, `_CREATE_MARKER`, `_SET_ENTITY_ROBBERY_INFO`,
  `VI_CREATE_PED_ASYNC` (create peds with `Ped.Create` instead), `TERMINATE_THREAD`,
  `_REQUEST_THREAD_EXIT`, `SET_THIS_THREAD_PRIORITY`, `SET_THIS_SCRIPT_CAN_BE_PAUSED` and
  `NETWORK_SET_SCRIPT_IS_SAFE_FOR_NETWORK_GAME`. Their reference entries say "Refused to
  resources".
- **A handle must be one the game gave.** Volumes, item sets, prompts, interactions, cover
  points, scenario blocking areas, looped particle effects, shape tests, interiors, script
  instances, localized texts and the other numbered handles are held to the game's own lists before
  the call: a number that is not such a handle is refused, with an error naming the native, the
  value and the list, and the native does not run. 0 and -1 still mean "none" where the native takes them
  (volumes, item sets, prompts and the other handles of the shared list); for interiors, script
  instances and texts -1 is refused. A handle whose object is gone is not an error: the native
  finds nothing, as before, so testing an old handle keeps working.
  Both handles of [`_SET_INSTANCE_PARENT`](ref:native/_SET_INSTANCE_PARENT) must name live script
  instances. Each native's reference says which of its parameters take such a handle.
- **Time never runs slow.** [`SET_TIME_SCALE`](ref:native/SET_TIME_SCALE) with a value below
  `1.0` is refused, with an error naming the native, the value and your resource: every player
  shares one world, and slow motion in one game would slow the cars and people that game runs for
  everyone. `1.0` and above are given to the game as usual. The game's own slow motion (its menus,
  the focus ability, slow motion at death) stays off too while a player is on a server, and the
  pause menu and the map do not pause the world.
- **Some natives take only the player's own person.**
  [`GET_VEHICLE_PED_IS_ENTERING`](ref:native/GET_VEHICLE_PED_IS_ENTERING) and
  [`IS_PED_GETTING_INTO_A_VEHICLE`](ref:native/IS_PED_GETTING_INTO_A_VEHICLE)
  answer about the player's own person only. A call with someone else (another player or a person
  of the street) is refused, with an error naming the native and your resource. Ask them about `PLAYER_PED_ID()` only.
- **Nine natives take only an entity of their kind that is there.** It must be what they are for,
  and in that player's game: `FORCE_PED_TO_OPEN_PARACHUTE`,
  `IS_USING_SLIPSTREAM`, `KNOCK_PED_OFF_VEHICLE`, `REPORT_POLICE_SPOTTED_PLAYER` and
  `_SET_PED_MELEE_ONLY` a person, `SET_TAXI_LIGHTS`, `SET_VEHICLE_TURRET_SPEED_THIS_FRAME` and
  `_TRIGGER_VEHICLE_ITEM_EVENT` a vehicle, `SET_OBJECT_FORCE_VEHICLES_TO_AVOID` an object. A call
  with anything else is refused, with an error naming the native and your resource.
- **Doors and windows wait for the car's model.** Right after a car is made or comes near, its
  model may still be loading. Until it is loaded, these natives are refused with an error naming
  the native, the argument and your resource ("this vehicle's model is not loaded yet"):
  [`SET_VEHICLE_DOOR_SHUT`](ref:native/SET_VEHICLE_DOOR_SHUT),
  [`SET_VEHICLE_DOORS_SHUT`](ref:native/SET_VEHICLE_DOORS_SHUT),
  [`_FORCE_VEHICLE_DOORS_CLOSED`](ref:native/_FORCE_VEHICLE_DOORS_CLOSED),
  [`SET_VEHICLE_DOOR_LATCHED`](ref:native/SET_VEHICLE_DOOR_LATCHED),
  [`SET_VEHICLE_DOOR_CONTROL`](ref:native/SET_VEHICLE_DOOR_CONTROL),
  [`_SET_CARGO_COMPARTMENT_OPEN`](ref:native/_SET_CARGO_COMPARTMENT_OPEN),
  [`_SET_CARGO_COMPARTMENT_LOCKED`](ref:native/_SET_CARGO_COMPARTMENT_LOCKED),
  [`ROLL_DOWN_WINDOW`](ref:native/ROLL_DOWN_WINDOW),
  [`ROLL_DOWN_WINDOWS`](ref:native/ROLL_DOWN_WINDOWS),
  [`ROLL_UP_WINDOW`](ref:native/ROLL_UP_WINDOW),
  [`IS_VEHICLE_WINDOW_INTACT`](ref:native/IS_VEHICLE_WINDOW_INTACT),
  [`SMASH_VEHICLE_WINDOW`](ref:native/SMASH_VEHICLE_WINDOW) and
  [`REMOVE_VEHICLE_WINDOW`](ref:native/REMOVE_VEHICLE_WINDOW). When you get this error, try again a moment later,
  for example from a `Timer` or the next time your code runs.

## Trust

An answer comes from the player's game, and a cheater controls their game. Use natives to show and
to do. Decide money, items and permissions from what the server itself knows.

## Care

A native runs in the player's game exactly as given. The game guards each call, so a native that
faults (a wrong handle, a number where the native expects something else) does not crash the game
without a word. It does not go on either: **the game ends**, and says why.

Every native holds the game's native lock while it runs, and one stopped half-way by a fault never
lets go of it. Every later native, the game's own included, would wait for it forever: the game
would freeze. So after any fault inside a native the game ends at once:

- the player sees, in the launcher, which resource called which native, and is asked to tell the
  server's owner;
- the player's `framework.log` has the native with every argument it was given, the fault, and
  whether the lock was still held;
- the server's console shows the player's game ending itself, with the resource, the native and
  the same reason.

So test a native you have not used before on your own game first, with the arguments the
reference gives, and check what a native returns before you hand it to the next. Not everything
is caught.

`GET_CLOSEST_VEHICLE` is safe to call: the game's own version of it faults near a vehicle without
seats, and ROME VI repairs that in the game.

[`START_NEW_SCRIPT_WITH_NAME_HASH`](ref:native/START_NEW_SCRIPT_WITH_NAME_HASH) starts nothing
once the player's game has reached free roam, which on a server it has by the time a resource
calls it: it answers 0, no thread. ROME VI refuses the game's script starts there so that the
game's story, its missions and their scripts stay out of the server's world.

Which natives can reach outside the game (files, network) has not been reviewed one by one.

## Fading the screen

A screen fade is a request the player's game keeps: the screen goes dark while any request is
open, and comes back once each is revoked.

- [`_INITIATE_SCREEN_FADE_OUT(owner, duration, …, kind)`](ref:native/_INITIATE_SCREEN_FADE_OUT)
  asks for one. `owner` is a hash of your choosing that names your request; `duration` is how
  long the fade takes, in milliseconds; `kind` is the last argument.
- [`_REVOKE_SCREEN_FADE_OUT(owner, duration, kind)`](ref:native/_REVOKE_SCREEN_FADE_OUT) takes it
  back, with the same owner and kind.
- [`IS_SCREEN_FADED_OUT`](ref:native/IS_SCREEN_FADED_OUT) and
  [`IS_SCREEN_FADED_IN`](ref:native/IS_SCREEN_FADED_IN) say when it has got there: wait for them
  in an in-game function before you move the player.

Always revoke what you asked for. A resource that stops with a fade still open has it taken back
by ROME VI in each game, and every fade goes when the player's session ends. The middle arguments are not known
yet (the examples pass 0 and false), and none of this is **tried in the game yet**.

## The player's own person

What a resource changes of the player's own person with these natives, ROME VI gives back when
the resource stops, as it does a fade:

| Native | Changed when | Given back with |
| --- | --- | --- |
| [`SET_ENTITY_VISIBLE`](ref:native/SET_ENTITY_VISIBLE) | `false` | `SET_ENTITY_VISIBLE(ped, true)` |
| [`FREEZE_ENTITY_POSITION`](ref:native/FREEZE_ENTITY_POSITION) | `true` | `FREEZE_ENTITY_POSITION(ped, false)` |
| [`SET_ENTITY_INVINCIBLE`](ref:native/SET_ENTITY_INVINCIBLE) | `true` | `SET_ENTITY_INVINCIBLE(ped, false)` |
| [`SET_ENTITY_COLLISION`](ref:native/SET_ENTITY_COLLISION) | either switch `false` | `SET_ENTITY_COLLISION(ped, true, true, true)` |
| [`SET_ENTITY_ALPHA`](ref:native/SET_ENTITY_ALPHA) | below 255 | `RESET_ENTITY_ALPHA(ped)` |
| [`SET_ENTITY_CAN_BE_DAMAGED`](ref:native/SET_ENTITY_CAN_BE_DAMAGED) | `false` | `SET_ENTITY_CAN_BE_DAMAGED(ped, true)` |
| [`SET_ENTITY_PROOFS`](ref:native/SET_ENTITY_PROOFS) | any proof | `SET_ENTITY_PROOFS(ped, 0, false)` |

Only calls given the player's own person as the game's handle (from `PLAYER_PED_ID`) count, and
a call that puts the setting back yourself (`SET_ENTITY_VISIBLE(ped, true)`, `RESET_ENTITY_ALPHA`)
forgets it. While another running resource still holds the same setting, it is left as that
resource has it. Everything is given back when the player's session ends. None of it is **tried in the
game yet**. What the server keeps on the
player itself ([`Player:SetInvincible`](ref:method/Player:SetInvincible),
[`Player:SetFrozen`](ref:method/Player:SetFrozen)) is applied again by ROME VI a moment later.

## Drawing on screen

GTA VI's script natives for drawing on the screen are not known yet. Draw with a
[page](pages.md) instead: it does the same without a loop.
