---
title: Game natives
description: Run GTA VI's script natives in a player's game from the server, with InvokeNative, callbacks and AwaitNative, and the rules for names, numbers, entities and memory.
audience: developers
order: 9
section: In players' games
---

# Game natives

Natives are the game's own script functions: `SET_ENTITY_HEALTH`, `GET_ENTITY_COORDS` and
6,829 more in the supported build. They run in a player's game, never on the server. On FiveM
a client script calls them. On ROME VI the **server script** does, naming the player whose game
runs it.

## Three ways to call one

| Function | What it does |
| --- | --- |
| [`InvokeNative(player, native, ...)`](ref:function/InvokeNative) | Runs it in that player's game. Nothing comes back. `-1`: in every player's game |
| `InvokeNative(player, native, ..., function(ok, ...) end)` | Runs it, then calls your function with what it returned (`ok` is `true`), or with why it could not run (`ok` is `false`, then the reason) |
| [`AwaitNative(player, native, ...)`](ref:function/AwaitNative) | Runs it and returns what it returned. Inside `CreateThread` only, because it waits. An error when the game could not run it |

```lua
RegisterCommand('whereami', function(player)
    -- With a callback: called when the answer comes back.
    InvokeNative(player, 'PLAYER_PED_ID', function(ok, ped)
        if not ok then return print('could not ask: ' .. ped) end
        print('their ped handle is ' .. ped)
    end)

    -- With await, in a thread: reads top to bottom.
    CreateThread(function()
        local ped = AwaitNative(player, 'PLAYER_PED_ID')
        local coords = AwaitNative(player, 'GET_ENTITY_COORDS', ped, true)
        print(('%s is at %.1f %.1f %.1f'):format(GetPlayerName(player), coords.x, coords.y, coords.z))

        -- Fire and forget: nothing to wait for.
        InvokeNative(player, 'CLEAR_PED_BLOOD_DAMAGE', ped)
    end)
end, false)
```

## Names

- Any name the reference lists, in either spelling: `SET_ENTITY_HEALTH` or FiveM's
  `SetEntityHealth`. Or the hash as a string: `'0x742054EA53D89812'`.
- A hash stands only for the named native it belongs to: a native runs only if the reference
  lists it under a name.
- A name starting `_` (`_SET_ENTITY_GHOSTED`) was proposed by someone without proof, and runs.
  The few natives nobody has named (`_0x…`), and hashes the reference does not know, are
  refused.
- **These are GTA VI's natives.** Many share a name with GTA V's, and some of those take other
  arguments. GTA V's `CREATE_VEHICLE`, for one, does not exist in GTA VI. ROME VI never maps a
  GTA V name or hash to a GTA VI one. Look each native up in the reference, for example
  [`GET_ENTITY_COORDS`](ref:native/GET_ENTITY_COORDS).

## Arguments

Arguments are checked against the reference **before anything is sent**. A mistake is an error
in your script that names the parameter.

- Numbers, `true`/`false` and strings.
- A `Vector3` is three numbers in a row, or a table with `x`, `y`, `z`.
- A `Hash` (32 bits) may be given as its name: `'WEAPONSPEC_PISTOL_SERVICE_DEFAULT'` is hashed
  as [`GetHashKey`](ref:function/GetHashKey) hashes it.
- A model key (a `Hash64 modelKey`: `REQUEST_MODEL`, `IS_MODEL_VALID`, `HAS_MODEL_LOADED`,
  `CREATE_OBJECT`...) may be given as the model's name: `'airbus'` is turned into its 64-bit key,
  as [`GetModelKey`](ref:function/GetModelKey) turns it. `GetHashKey('airbus')` is **not** a
  model key: a model native given it finds no such model. The other `Hash64` parameters (a
  door's handle, an IPL's key) take a number only.
- Arguments left off the end are zero.

## Results

- A `Vector3` comes back as a `vector3`: `.x`, `.y`, `.z`, and `#(a - b)` is a distance.
- `BOOL` comes back as `true` or `false`.
- A native that returns nothing gives nothing.
- A parameter the native writes into takes [`NativeOut(kind)`](ref:function/NativeOut):
  `'int'`, `'float'`, `'bool'`, `'vector3'`, `'entity'`, or a number of cells. What it wrote
  comes back after the native's own result. Left off the end, the game makes room by itself.

## Entities

Entities (`Entity`, `Ped`, `Vehicle`, `Object`) are **not numbers** in this game. A native
gives you a handle, a string of 32 hex digits, that you hand to the next native, **in the same
player's game**. No entity is `nil`.

- A handle means nothing in another player's game. Never pass one player's handle to
  another's.
- A player's ped handle stays the same until they respawn: ask once, keep it in a table by
  player, and forget it on `playerDropped` and on a new spawn.
- A native may also name a **shared** vehicle, ped or object by its server id (the number
  `CreateVehicle` gave you). Each game runs it on its own copy of that entity, and a game that
  has no copy (the entity is far from its player) refuses the call.

```lua
-- Ghost a shared vehicle in every game.
InvokeNative(-1, '_SET_ENTITY_GHOSTED', vehicle, true)
```

A game that comes near the vehicle later makes its copy then: call the native again for it.

## Numbers, memory and why some calls are refused

A script never hands the game an address. These rules make sure of it, and they explain the
errors you may see:

- **Numbers are 32 bits.** For an `int`, an `Any` or a handle (`Blip`, `Cam`, …) the game
  keeps the low 32 bits and drops the rest (`-1` is still `-1`).
- **Model keys keep 64 bits.** A `Hash64` parameter (`REQUEST_MODEL`, `HAS_MODEL_LOADED` and
  the other model natives) takes the whole key, as `GET_ENTITY_MODEL` and `GetModelKey(name)`
  give it: a Lua integer, often negative. Keep it an integer: through a float it loses its low
  bits and names another model, or none.
- **A number that points into memory in use is refused**, with an error naming the native, the
  parameter and your resource. The game keeps the memory a 32-bit number could reach empty,
  so a number cannot be aimed at memory.
- **Pointers.** Where a native takes a pointer, give a string, or `NativeOut(kind)` for one it
  fills. Never a number.

## It is not instant

The call travels to the player's game, runs on its next frame, and the answer travels back:
up to about half a second, and 10 seconds at most before `AwaitNative` gives up (the player
left, or their game is still loading).

- Do not ask every frame. Tell the game what to do (`InvokeNative` with no callback costs one
  message), and ask only for what the server cannot know.
- What the server already tracks needs no native: who is online (`GetPlayers()`), where
  players are (`GetEntityCoords(player)`), a shared vehicle's state.
- For every-frame work, write an [in-game function](in-game-functions.md). It calls natives
  directly in the game, with no round trip.
- Up to 1,024 calls wait for a player whose game is not taking them; the oldest are dropped
  after that.

## Trust

The answer comes from the player's game, and a cheater controls their game. Use natives to
show and to do. Decide money, items and permissions from what the server itself knows.

## Care

A native runs in the player's game exactly as given. The game guards each call: one that
faults (a wrong handle, a bad pointer inside the game) fails with an error naming the native,
and the game goes on. That catches the common crash, not everything. A native that never
returns, overflows the stack or damages the game's memory without faulting is not caught, and
one stopped half-way may leave the game in a state it does not recover from. The two natives
known to always crash are refused.

Which natives can reach outside the game (files, network) has not been reviewed one by one.

## Drawing on screen

GTA VI's script natives for drawing on the screen are not known yet. Draw with a
[page](pages.md) instead: it does the same without a loop.

## The list

The reference has every native: its hash, its parameters and return type as far as they are
known, and how sure the name is. Names like `arg2` and types like `Any` mean nobody knows yet.
