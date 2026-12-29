# Game hooks: damage, explosions, projectiles, fire

What the game executable does when something is hurt, explodes, is launched or burns, where the
framework hooks it, and what is proven so far. Two more hooks live beside them: free roam's
refusal of later script starts (`hooks/starts.rs`, section 6) and the join's held loading screen
(`hooks/loading.rs`, section 8), and the answers to the game's questions about unlocks
(`unlocks/`, section 10). Code:
`crates/romevi-game/src/hooks/` (addresses in `sites.rs`, decoding in `decode.rs`, the policy in
`policy.rs`) and `crates/romevi-client/src/combat/hits.rs` (the fight's use of them).

Build: `game_scarlett_master.exe`, Xbox Series build 1.0.2.1 (the one `image::SUPPORTED_BLAKE3`
names). Offsets are from the image base (`0x140000000` in the file). Every function was found in
the stripped executable by its callers, its callees and the script natives that reach it; names
are ours.

**Status.** All of this was found and checked statically: disassembly, decompilation and the call
graph of the executable. None of it has run in the game. Section 6 lists what the game must
confirm.

## 1. Damage

Every damage goes the same way, whatever caused it:

```
cause ── DamageInfo ctor +0x1F9DE60 (17 sites, each followed by DamageApply)
      └─ DamageApply(info, victim, response, flags, amount, ...) +0x1F9ED70
            SetVictim(info, victim, ...)                +0x172B3D0
            if (!Compute(info, response)) return;       +0x172B5C0   <- hooked (entry)
            +0x161DAD0(info, response)                  (skips when cancelled)
            jmp Consequences(info, response)            +0x1C06840   (events, AI, stats, death)
```

`Compute` (`+0x172B5C0`) has three callers: `DamageApply` (`+0x1F9EDF8`), `+0x4BBDD54`, and a tail
jump (`E9`) at `+0x172B321`. Each path reaches `Consequences` only after `Compute`. The tail jump
means the call sites cannot all be replaced, so the hook sits at the entry of `Compute`. Its
prologue is eight pushes (`41 57 41 56 41 55 41 54 56 57 55 53`), all whole instructions and
position independent. Confidence: **high** that every damage the game applies passes through
here. **Medium** that vehicles and objects use it too; the callers found are mostly peds.

`DamageInfo` fields the hook reads (constructor `+0x1F9DE60`, init `+0x172B330`):

| Offset | Field | Evidence |
| --- | --- | --- |
| `+0x10` | flags (u64) | init |
| `+0x20` | victim entity | written by `SetVictim` |
| `+0x58` | bit 0: cancelled | `Consequences` and `+0x161DAD0` return at once when set |
| `+0x60` | inflictor, as a pool handle | from the constructor's inflictor argument |
| `+0x68` | the body part hit: a component reference `{u32 instance handle, u16 component, u16}`, from `+0x16A100(entity, boneHash)` (default bone `0x8133DE19`, `SKEL_Pelvis`); the hook turns it into a bone tag the game's way (`+0x302820`, see `docs/framework/GAME.md`) | constructor |
| `+0x70` | amount (f32) | passed by pointer to `+0x3BA4E60`, which computes and applies |
| `+0x7C` | weapon hash | the 24-byte weapon block at `+0x78` |

`Compute` starts:

```
mov  rsi, rdx                 ; response
mov  rbx, rcx                 ; info
test byte [rsi+8], 1
je   go_on
or   byte [rbx+0x58], 1       ; cancelled
jmp  return_false
go_on: ... mov byte [rsi+8], 0 ...
```

**Blocking.** The hook sets bit 0 of `response+8` on entry. `Compute` then takes the game's own
cancel path: it marks the info cancelled and returns false, so health is untouched,
`+0x161DAD0` is skipped and `Consequences` never runs. Otherwise the game clears that byte
itself.

**Changing the amount.** The hook writes the new f32 to `info+0x70` before `Compute` reads it.

The inflictor handle is decoded the way the game encodes it (`+0x3B01160`):

```
pool       = *(POOLS + type * 8)        ; POOLS = +0xABBE7C0
slot       = ((entity - pool->base) / pool->stride) & 0x1FFFF
generation = pool->generations[slot] & 0x7FE0000
handle     = (type & 0x1F) << 17 | slot | generation << 5
```

The hook turns it back into an address only when the slot still holds that generation.

The entity type byte is at `+0x30` (2 vehicle, 3 ped, 4 object). The local player's ped is
`*(+0xAB56E38)`; `PLAYER_PED_ID` reads that same pointer (`+0x5172940`).

### 1.1 Callers worth knowing

| Address | What | Confidence |
| --- | --- | --- |
| `+0x2B836F0` | `ApplyDamageToPed(ped, inflictor, f32 amount, weaponHash, component, bool)`: behind `APPLY_DAMAGE_TO_PED` (`+0x4BD88B0` → `+0x4BE15B0`) and `SET_ENTITY_HEALTH` when lowering with a killer (`+0x3C13BE0` → `+0x3C273D0` → `+0x4BEFAE0`, weapon `0xBC06B800`) | high |
| `+0x1CA4000` | Damage event constructor (vtable `+0x6209CE0`); event path `+0x1CA3F70` → `+0x1CA4220` → `DamageApply` | medium |
| `+0x1B90140` | Physics contact / collision damage | medium |
| `+0x283BE30` | Weapon exhaustion damage (`0x364A29EC`) | medium |
| `+0x3BA7F60` | Continuous damage, rate × time step (fire, gas) | medium |
| `+0x4BE85F0` | `EXPLODE_PED_HEAD` (amount 1000) | high |
| `+0x191D9B0` | Ped health setter (stored encrypted, `+0x186A850`) | high |
| `+0x0E0A0A0` | `CWeapon::Fire(weapon, params, _, _)`, 18 direct calls, including `SHOOT_SINGLE_BULLET` (`+0x3E844A0` → `+0x3EB4010` → `+0x3EB3A90`) | high |
| `+0x0E0A370` | Prepares a shot: `(weapon, out prepared, params)`. Called by `CWeapon::Fire`, and at `+0x254DBCD` and `+0x254E2FF` for shots the game fires later | high |
| `+0x0E0A130` | Fires a prepared shot: `(weapon, prepared, _, kind)`. Called by `CWeapon::Fire` (`+0x0E0A0D1`) and by the queued work of a shot prepared earlier (`+0x25262F5`). **Hooked at both calls**, so that no shot goes past the hook. In the game (2026-12-25) a pistol on foot took only the first; what takes the second is not known | high |

Bullets and blows: the function that resolves a bullet's ray into a hit was **not** pinned down.
It does not need to be. A hit becomes damage only through `Compute`, and the info there holds
the inflictor, the victim, the weapon, the body part and the amount. So the hit claim is made
there: the local player is the inflictor and the victim is a stand-in. The hook on the prepared
shot gives the shot itself:

| Field of `CWeapon::Fire`'s parameter block | Meaning |
| --- | --- |
| `+0x50` | the shooter, checked as a ped (`[+0x30] == 3`) |
| `+0x68` | pointer to a matrix |
| `+0x70` | pointer to the muzzle |
| `+0x78` | pointer to the end point |
| `+0xE8` | range |

The prepared block starts as a copy of these (the shooter at `+0x50` as well), with the muzzle
itself at `+0x110` and the end point at `+0x120`. The copied pointers may be stale by then.

## 2. Explosions

```
ADD_EXPLOSION        +0x3C04930 → +0x593BE00 ┐
ADD_OWNED_EXPLOSION  +0x3C04BB0 → +0x3C38540 ┤
vehicles, projectiles, the explosion manager ┴→ AddExplosion(args, u8, u32)  +0x1C581A0
        queues into 8 slots (+0x76458C0); a job (+0x2518FB0) runs them →
        CreateExplosion(args, projectile, force) -> bool  +0x2518FE0
        (queue full: tail jump at +0x1C5846F straight to CreateExplosion)
```

The hooks replace **all 21 direct calls to `AddExplosion`**. They also replace the **4 direct calls
to `CreateExplosion`** that do not come from a request: `+0x2545699`, `+0x3AF2150`, `+0x3C00805`,
and `+0x3B03343`, a projectile detonating with its projectile in `rdx`. The job's call
(`+0x2518FC2`) and the tail jump are left alone, so each explosion is seen once.

`AddExplosion`'s result is unused at every site. A blocked request returns 0. A blocked
`CreateExplosion` returns false, as when the game could not make one; the callers at
`+0x3B03343` and `+0x3C00805` test it.

`ExplosionArgs` (0x140 bytes, constructors `+0x1C58060` / `+0x1C58180`), mapped from the natives'
arguments:

| Offset | Field | Confidence |
| --- | --- | --- |
| `+0x00` | type (u32) | high |
| `+0x10` | position | high |
| `+0x20` | what exploded | medium |
| `+0x28` | the owner (who is blamed) | medium |
| `+0x3C` | damage scale (f32) | medium |
| `+0x48` | camera shake | medium |
| `+0x54` | audible | medium |
| `+0x55` | invisible | medium |

Explosion damage reaches entities through the damage funnel (section 1), so stand-ins are
protected there as well.

## 3. Projectiles

| Address | What | Confidence |
| --- | --- | --- |
| `+0x3B01160` | Projectile set-up `(component, _, weaponHash?, _, owner entity, ...)`: writes the owner's handle (`+0x2C`), fuse and flags. Called from `+0x2523F50` (thrown / converted weapon objects, `_SHIFT_WEAPON_OBJECT_TO_PROJECTILE` via `+0x4A9AEA0`), `+0x2526520` and `+0x2C372B0`. **Observed, not blocked.** | medium |
| `+0x3B02E80` | Projectile detonation: builds the explosion and calls `CreateExplosion` at `+0x3B03343` (hooked as an explosion, with the projectile) | high |
| `+0x3B02C10` | Trigger detonation; `EXPLODE_PROJECTILES` (`+0x4A81580` → `+0x4AB5F80` → `+0x2568280`) walks the projectile pool (`+0x99AAF70`) and calls it | high |

Launch: rockets and grenades fired from a weapon go through `CWeapon::Fire` (observed). Whether
every launched projectile also passes through `+0x3B01160` must be checked in the game.

## 4. Fire

```
START_SCRIPT_FIRE  +0x3C170A0 → +0x3C22D80 ┐
START_ENTITY_FIRE  +0x3C16D70 → +0x3C231A0 ┴→ StartFire(desc) +0x3A11DD0
      desc+0x10: the entity (type 2..4), or none: a fire in the world
      → one of four creators, each (params) -> fire, or 0 when none was made
```

| Creator | Target | Burning entity in params | Direct calls (all hooked) |
| --- | --- | --- | --- |
| `+0x5AFA990` | the world | position at `+0x00` | 6 |
| `+0x3A10980` | a ped | `+0x40` | 9 |
| `+0x0B6F7E0` | a vehicle | `+0x50` | 5 |
| `+0x1767760` | an object | `+0x50` | 6 |

The parameter offsets come from `StartFire`'s construction of each block. Other callers build
the blocks with the same constructors (`+0x5CAFB00`, `+0x50E1440`, `+0x56F18B0`, `+0x57BD760`).
`+0x197D2A0` calls three of the creators and is most likely the fire manager's spread. Spread is
caught by the same hooks.

A blocked creator returns 0. `StartFire` turns that into its own failure value
(`cmp rax,1; sbb eax,eax; or eax,ebp`).

## 5. Damage and death by order

Script natives suffice; no engine function needs calling directly:

| Native | Handler | Use |
| --- | --- | --- |
| `SET_ENTITY_HEALTH` | `+0x3C13BE0` | the server's health; with a killer and a lower value it goes through `ApplyDamageToPed` and the funnel, so a death has a cause |
| `APPLY_DAMAGE_TO_PED` | `+0x4BD88B0` | an amount, through the funnel |
| `SET_ENTITY_INVINCIBLE` | `+0x3C14370` | stand-ins |
| `NETWORK_RESURRECT_LOCAL_PLAYER` | `+0x4C15360` | see below |

These pass through the hooked funnel, so the policy has to let orders through:

- `hooks::ordered(|| ...)` allows everything caused on that thread while it runs;
- `Policy::pass(victim, count, until_frame)` lets the next damages to that victim through, in
  case the game applies an order's damage a few frames later (queued events).

`fight::tick` runs inside `ordered`, and each `damage` order grants a pass to its target
first.

**`NETWORK_RESURRECT_LOCAL_PLAYER`: both addresses are right.** `+0x4C15360` is the native's
handler: it takes the native lock (`+0x4B40` on `+0xAAD44E0`), writes its own hash
`0x557C530415DC3B61` when asked, and calls `+0x4C1DAD0` at `+0x4C153AF` with the arguments
unpacked. `+0x4C1DAD0` is the worker; that handler is its only caller. The framework calls
natives by handler, so `natives.tsv`'s `+0x4C15360` is correct and stays; GAME-NETWORK.md's
`+0x4C1DAD0` names the worker behind it.

## 5.1 The hit marker

A hit that is held back never reaches the game's `Consequences`, where it marks a hit at the crosshair, so
`hit_marker.rs` marks it instead. Read in the image's code (2026-12-25), **not yet seen in the game**:

| Address | What | Confidence |
| --- | --- | --- |
| `+0x74F8AA8` | pointer to the crosshair's state (the HUD's object `+0x888D8`), read by `+0x353470` | high |
| `+0x5EBC4D0` | `(crosshair, flags)`: `or byte ptr [rcx+0x1C9], dl`; 13 calls, one from `Consequences`' side (`+0x161D140`) with `1` when health was lost, `2` when the victim went down | high |
| `+0xBBB140` | the crosshair's update, each frame: takes `+0x1C9` to `+0x1C8`, empties it, and gives the marker's kind to the crosshair's movie (`sfShowHitmarker`) | high |
| `+0x27F3800` | the marker's kind from the flags. 0 when the player's setting is off (byte `+0x398` of the HUD settings) or the crosshair is in a state that shows none. With `0x01` it asks the ped under the crosshair, and some are not marked; with `0x08` it does not. `0x08`: 1, a hit. `0x08 | 0x02`: 4, a kill | high for the code, medium for what 1 and 4 look like |

The kinds 2 (armour or no harm), 3 (a weak spot) and 6 are not used. No sound is played from there; whether the
movie plays one has to be heard. Bullets on vehicles are marked before `Compute` (`+0x5757260`), which the
hooks leave alone.

## 6. The hook interface

`romevi_game::hooks`:

| Item | What |
| --- | --- |
| `install(&Image) -> Result<Report, Error>` | Patch everything above, once, during attach. `Report` counts the patches and lists any the runtime refused (it refuses when the bytes are not exactly what was expected, and then changes nothing). |
| `enable(bool)` | Installed hooks pass every call through, unseen, until enabled. |
| `with_policy(\|p\| ...)` | Change the `Policy`: per kind a `Rule` (`Allow`, `Block`, `Scale(f)`), what to `Observe`, the stand-ins (`add_stand_in`, `set_stand_ins`, ...), `harmless_stand_ins`, the copies of shared vehicles (`set_vehicle_copies`), `pass`, and `withhold_blasts` with `blast_weapons` and `blast_near` (phase 3: the local player's explosion and fire damage is the server's). The default allows everything and records nothing. |
| `ordered(\|\| ...)` | Server orders. |
| `next_frame()`, `frame()` | The frame count passes run on. |
| `drain() -> (Vec<Event>, dropped)` | What was observed: `Damage { damage, decision }` (`decision.claim`: the local player hurt someone else), `Explosion` and `Fire` (each with `ordered`: made inside `ordered`), `Projectile`, `Shot`. At most 1024 wait. |
| `entity_address(&Image, value: u128)` | A script entity value to the entity's address, through the game's own lookup (`+0x7BA630`, used by `GET_ENTITY_HEALTH`); main thread only. |
| `starts::install(&Image) -> i32` | Free roam's, not the policy's: installed on its own during attach, whatever the `ROMEVI_GAME_HOOKS` switch says. Replaces the one call to the start-by-name worker (`+0x3DDF4AB` → `+0x3DDF4F0`, `E8 40 00 00 00`; checked before the runtime is asked, -1 when the bytes differ). Once free roam has begun (`story::begun`), a start of any script but `story000` (`0x5B5EEFFE`) answers 0, "no thread". `starts::refused()` gives each refused hash once, `refused_count()` counts them all. See `docs/framework/GAME.md`, "Free roam". |
| `loading::install(&Image) -> i32` | The join's, not the policy's: installed during attach unless `ROMEVI_JOIN_HOLD=0`. Replaces the two calls that take the loading screen down (section 8); both or neither. `held()`, `asked()`, `release()`. |

Decisions, in order:

| Call | Rule |
| --- | --- |
| Damage | ordered or passed → allow. Victim a stand-in or a vehicle copy → block. Inflictor a stand-in with `harmless_stand_ins` (the default) → block. With `withhold_blasts`, the local player hurt by a weapon in `blast_weapons`, or before the frame `blast_near` set and by no other ped → block. Otherwise the damage rule. |
| Explosion | ordered → allow. Owner a stand-in with `harmless_stand_ins` → block. Otherwise the rule; `Scale` multiplies the damage scale. |
| Fire | ordered → allow. On a stand-in or a vehicle copy → block. Otherwise the rule (`Scale(0)` blocks; any other scale allows). |
| Projectile, shot | observed only |

A scale that is not a finite number of zero or more, or that overflows, leaves the game's amount
as it was. An amount is never negative.

Where things happen:

- The hooks run on whichever game thread makes the call.
- They read through the runtime's guarded read, decide under a short lock and never call the game
  while holding it.
- A panic in a hook is caught, and the call goes ahead.

**In the client** (`combat/hits.rs`), unless `ROMEVI_GAME_HOOKS=0` (default `1`):

- the policy observes damage, shots, explosions, fires and projectiles, and withholds the local
  player's explosion and fire damage (`withhold_blasts`);
- each frame the stand-ins' addresses become the policy's stand-ins, and the copies of shared
  vehicles this game does not simulate its vehicle copies (no damage, no fire, but their
  collisions stay the game's: a vehicle copy is not a harmless inflictor); the vehicles this
  game simulates are handed to `combat/blasts/` by address, which names them in its claims;
- while the local player is on fire the game tells the server when it starts and stops
  (`blast.burning`), and once a session whether the hooks are on (`game.hooks`): without them
  the server adds no burn damage, the game's own fire damage being withheld from nobody;
- the local player's shots and the damage they did to stand-ins become `fight::report`s: the
  ray from the muzzle to the end point, or the camera when the shot did not say; the weapon; the
  stand-in's player and position. Damage to a stand-in with no shot that frame (a blow) is
  reported from the player toward the stand-in. The game's own amount is never sent. The bone
  hit is sent as the game's bone tag (0 when the reference does not resolve); the server names
  the body part from it.

## 7. What the game must confirm

1. That blocking through `response+8` stops everything: no health change, no hit reaction, no
   damage event, no death. And that leaving the bit set does not upset the caller.
2. That gunshots, blows, explosions, falls and vehicle impacts all reach `Compute`, and with what
   inflictor. That vehicles and objects reach it too.
3. That damage to an invincible stand-in still reaches `Compute`. If the game drops it earlier,
   the hit claim needs the shot's ray alone, or the stand-ins must not be invincible and rely on
   the hook instead.
4. ~~The shooter, the muzzle and the end of a shot.~~ Seen on 2026-12-25: right for the local
   player's shots.
5. The `ExplosionArgs` fields at `+0x20` to `+0x55`, and that a blocked `CreateExplosion` (false) and a
   blocked fire (0) leave their callers in order. That includes the queued-job path, which still
   runs requests the hooks allowed.
6. Which threads call each hook, and that `SET_ENTITY_HEALTH` with a killer applies its damage on
   the calling thread (otherwise the pass covers it).
7. Projectile launch: that `+0x3B01160` sees every launched projectile and that its fifth argument
   is the owner.
8. That `+0x7BA630` returns the entity's address for a stand-in's script value, and for a
   vehicle copy's. That a vehicle's explosion carries the vehicle as `ExplosionArgs`' source
   (the client also looks at the owner), and that a fire on a vehicle names it. That
   `EXPLODE_VEHICLE` (not audible, invisible) wrecks a copy the policy keeps from harm (the
   client turns its invincibility off first), and that its blast, made inside `ordered`, is
   withheld from the local player by timing like any other.
9. Phase 3: which weapon key explosion and fire damage carries in `DamageInfo` (`+0x7C`), so the
   local player's can be withheld by it rather than by timing (`blast_weapons`; the client
   guesses `WEAPON_EXPLOSION`, `WEAPON_FIRE` and their `WEAPONSPEC_` names). That
   `player::position_of` (the ped's pose block at `+0x30`) holds for vehicles, objects and
   projectiles. That a projectile set-up's entity (`component+8`) is what `CreateExplosion`
   gets as its projectile, or as `ExplosionArgs+0x20`, so a detonation finds its launch. That
   `SHOOT_SINGLE_BULLET_BETWEEN_COORDS` with a launcher or thrown weapon makes a projectile
   owned by the stand-in, and that its blocked detonation leaves nothing behind; that
   `_REMOVE_ALL_PROJECTILES_OWNED_BY_PED` removes it. The arguments of `START_ENTITY_FIRE`
   (intensity, bone, flags), which the client fills with 1, 0, 0 (a player burns for 3 seconds,
   with 100 as well). `START_SCRIPT_FIRE`'s first is how long it burns, in seconds, its second how
   strong; a fire a metre above the ground burns unseen. And this build's explosion type numbers, which
   the server's table takes as the previous game's.

## 8. The join's loading screen

The game's own loading screen is held from attach until the framework's join hold
(`crates/romevi-client/src/frame/join_hold/`) takes it down: once the story is ended, the
player's look is made and the join spawn has landed (or a resource holds the spawn), or 60 s
(`JOIN_HOLD_LIMIT`) after the game asked, or 20 s (`NO_SPAWN_LIMIT`) after only the spawn is missing. Free roam ends the story 500 ms after that ask
(`story::AFTER_LOADING`): the opening mission has its world up by then and its cutscene has only
just begun, so it never plays. Asked to exit *before* it takes the loading screen down, the
mission leaves the screen up for good and the world never comes up, so the ask is the earliest
safe moment.

| What | Where (offset from the image base) | Notes |
|---|---|---|
| `SHUTDOWN_LOADING_SCREEN` `0x7779252003E86281` | handler `+0x4462B40`; it calls `+0x5A36890` at **`+0x4462B5A`** (`E8 31 3D 5D 01`), a jump to the worker `+0x1CD70A0` | The worker is one-shot: it returns if byte `+0x7453F08` is set, else sets `+0x7453F08` and `+0x7453F09` and takes the screen down |
| The first fade in | the fade helper `+0x2B1CBB0` (`cl` = 1 out, 0 in; reached from `+0x2B1C950` and `+0x2B1C9C0`) calls the worker at **`+0x2B1CCF2`** (`E8 A9 A3 1B FF`) on the first fade in (one-shot byte `+0x7BD5688`) | The only other caller of the worker in the image |
| `GET_IS_LOADING_SCREEN_ACTIVE` `0x6F9A64F38E2B40A7` | handler `+0x3CCE040` -> `+0x1F6A7C0` -> `+0x4F862D0`: dword `+0x7453ED0` != 0 | About 220 callers in the engine read the same test |
| `SET_NO_LOADING_SCREEN` | handler `+0x4460930` -> byte `+0x9DF78A8` | Not used |

So the screen comes down only when a script calls `SHUTDOWN_LOADING_SCREEN` or the first fade in
runs. While held, both calls are swallowed (answering 0) and the ask noted; released, the
framework runs `SHUTDOWN_LOADING_SCREEN`, which passes the gate to the worker. The replacements
pass the caller's four argument registers on and give back `rax`. Without the gate (another
build) the game takes the screen down itself; the join hold then reads
`GET_IS_LOADING_SCREEN_ACTIVE` going from up to down as the ask, and only hides the framework's
UI until then.

The join spawn is placed under the held screen and held there (`FREEZE_ENTITY_POSITION`,
`REQUEST_COLLISION_AT_COORD`) until `HAS_COLLISION_LOADED_AROUND_ENTITY` reads true for 500 ms or
5 s pass (`world/spawn/arrival.rs`); a first spawn after the screen is down (a held spawn)
does the same with the camera over the sky (`world::sky::rise_alone`), and a respawn 150 m or more away under the framework's own fade (`_INITIATE_SCREEN_FADE_OUT`, owner
`romevi_join_arrival`, kind 21). The read (`+0x2084750`) takes the body's own place in that moment and
asks the collision store about it, as `HAS_COLLISION_LOADED_AROUND_POSITION` does (`+0x5254E00`), so it
never answers for the place the player came from. Whether it reads true where the map has no
collision at all (the open sea, far out) needs checking in the game; if not, 5 s end it. The spawn's answer goes to the server once the player sees the
world. `framework.log` has `join: the loading screen comes down ... after the game asked (look
..., spawn ..., landing ...)`, a WARN naming what was awaited when the limit ended it, and whether
`_IS_CUTSCENE_PLAYING` read true then (logged only: its meaning is traced but not checked).

What the game must confirm: that a ped can be made and dressed, the player placed and the ground
loaded while the loading screen is held (the opening mission does the same under it, so it is
likely; the limit brings the screen down all the same and the WARN names the step that stalled);
that the half second after the ask ends the opening mission before any of its cutscene shows
(up to half a second of its sound may play under the screen); and that no story script takes the
screen down by another way than the two calls.

## 9. The population's creators (an experiment)

The game's own population can be refused where the game makes it, instead of being made and
then deleted by the shared streets (`crates/romevi-game/src/hooks/population.rs`,
`crates/romevi-client/src/world/streets/source.rs`). Off unless the developer switch
`ROMEVI_POPULATION_AT_SOURCE` names a mode; nothing is patched otherwise.

| What | Where (offset from the image base) | Evidence |
|---|---|---|
| Ped creator `fn(params, queued: bool) -> ped` | `+0xDC3F60`, first bytes `56 57 53 48 83 EC 40 8B 79 0C 48 89 CE 89 D3` | Its first step is `+0x5F30E0([params+0xC])` (the model is loaded); false returns null. Then `+0xDC3FB0` makes the ped |
| Its callers | **`+0xC63992`** (`E8 C9 05 16 00`, in `+0xC638F0`, `dl = 1`: the queue) and **`+0x23639AC`** (`E8 AF 05 A6 FE`, in `+0x23639A0`, `edx = 0`: at once) | The only two direct calls; no address of it is taken. Both callers already handle null |
| Vehicle creator `fn(params) -> vehicle` | `+0x2363CB0`, first bytes `56 48 83 EC 20 48 89 CE E8 D3 FF FF FF 84 C0 74 4C` | Its first step, at **`+0x2363CB8`** (`E8 D3 FF FF FF`), is `call +0x2363C90(params)` ("may be made": model checks in `+0x2363BA0`, then room in the pool `+0x2363C40`); false returns null. One direct caller (`+0xC2FA66`), no address taken |
| A vehicle's population type | `params+0x638` (u32) | `+0xF3DEB6`: `mov eax, [params+0x638]; and eax, 0xF`, merged into the entity's population word at `+0xE8`; `+0xF3F080` compares it with 7 |
| A vehicle's place | `params+0x650` to `+0x68F`, a 4x4 matrix; the position row at `+0x680` | `+0xF3EF83` to `+0xF3EFF1`: the four rows stored to the entity's `+0x40` to `+0x70` |
| A ped's place | the matrix at `params+0x10`, position row `params+0x40` | `+0xB4A36F` to `+0xB4A3D9`: the same code, on the params the creator passes as its sixth argument |
| A ped's population type | `params+0x04` (u32) | **Not proven statically** (the store was not found): every ped let through is read back and its own type and place compared |

Both creators have a "cannot be made now" path that returns null and that their callers take
every day (a model not loaded, a full pool). The filter answers "not now" there: the game's own
path, nothing created, nothing to delete. The three calls are replaced with the runtime's
`replace` (it refuses a site whose bytes are not that call; a kind with a refused site stays
unfiltered); the replacements read the params with guarded reads, decide under a short lock,
never call the game while holding it, and pass the call on after a panic.

The filter: the framework's `Rule` (`refuse`, a kind off, this game's cells). Refused are only
the population types 2 to 3 for vehicles and 2 to 5 for peds (`REFUSED_VEHICLE_TYPES`,
`REFUSED_PED_TYPES`): the parked-car generators' 4 and 5 are reported to leave their far-away
stand-in on screen when refused, so they stay with the streets' sweep. Script types (7 and
others outside 2 to 5) are never refused. Peds are refused only after 50 were read back with no
population type that differed from the params' (`peds_proven`).

| Mode | What is refused |
|---|---|
| unset or `0` | nothing is patched |
| `observe` | nothing: the calls are replaced and count; the peds made are read back |
| `empty` | also the population of a kind in an empty routing bucket, or at a density of 0 |
| `cells` | also the population in cells of the streets another game populates |

Not in the world, or with no server's world, the rule counts only. The streets' density
natives, sweep, `cover`, deletions and ghosts run as without it in every mode. Every minute
`framework.log` has `population at source (MODE): peds made by type {...} refused {...};
vehicles made {...} refused {...}; ped type mismatches N, place mismatches N (of N read back);
streets deleted D (again A, stuck S), cleared after a copy C, after waiting W`.

What the game must confirm: that the ped field is the population type (the mismatch counts at
0 in `observe`); that no join hangs and no stand-in car without texture stays in `empty`; that
the streets look as full from a second game in `cells`, with the "cleared after a copy / after
waiting" counts near 0.

## 10. Unlocks

What the game locks behind story progress (weapons, parts, clothes, styles and also features and
story steps) is one table: the object at the pointer `+0xA922F90`.

| Offset | Field |
| --- | --- |
| `+0x00`, `+0x04` | capacity (a power of two) and count (u32 each) |
| `+0x08` | the slots, 16 bytes each, open addressing by `id & (capacity - 1)`: the id (u32, 0 = empty), at `+8` a pointer to its flags byte |
| `+0x28` | a lock |
| `+0x48` | a state byte |

The flags: `0x01` new, `0x02` unlocked, `0x04` visible, `0x08` granted, `0x10` lootable, `0x80` has
a "new" mark (the mask each `UNLOCK_...` native's worker passes). An id is the 32-bit hash of an
item's name. In the memory of a running game (free roam, build 1.0.2.1) the table held 28,028 ids,
and every one of them is the hash of a name in the game's own name table: 23,752
of them are vehicle, weapon, clothing and style items of a known kind, the rest awards,
collectibles, fees, goods, story steps (`unlock_flow_...`) and features (`unlock_...`). A vehicle part is there as its shop item
(`vehiclemod_<part>`): none of the 41,469 part keys is an id, and all of the 12,477 known shop
items are. 24,842 ids were already unlocked; of those of a known kind, 1,344 were not.

`test(table, id, mask)` exists twice: `+0x93E920` (the natives and the outfit code) and
`+0x6132B0` (the game's own code), the same but for `je`/`jle`. Each calls the finder `+0x93E950` at its
`+0x0E` and tests the byte it gives; null answers no, and an empty table answers yes for
unlocked and visible. Both calls are replaced (`unlocks/site.rs`): for an id whose kind the
server's `unlock_...` settings open, the test reads a static byte of ours, the game's flags with
`0x02 | 0x04`. Everything else goes through.

- The table is never written: there is nothing to give back, and the next question after a
  setting changes, a session ends or a resource stops is answered by the game's byte.
- No native writes the table either. The one setter (`+0x93EA00`) is called by the grant function
  (`+0x93E830`, which uses the finder itself and the test with mask 8), from the award code and
  the save's loaders. The save's writer (`+0x2B263C0`) does not use the test.
- Before anything is replaced, both tests' first 19 bytes and the finder's first 16 are compared;
  one difference and nothing is.
- The kind of an id is `romevi_natives::unlocks` (generated, `tools/unlocks/generate.py`). An id
  of no kind is never answered. That matters: the same test decides features and entitlements.
  `unlock_gtaplus` (asked at `+0x101200` and `+0x15A7D80`) and the paid editions
  (`+0x2F20310`) are ids of this table, and so are `unlock_bank_frozen`, the cheats
  (`unlock_cheat_...`) and payments made (`..._paid`). "Everything" must never be answered.
- A single id may have a rule of its own (`unlocks/rules.rs`, the order `unlocks`), read before
  its kind. The server takes rules only for ids of a known kind.
- Callers of the finder that neither test covers: `+0x609C60` (a lookup of the whole byte, one
  caller, `+0x609A20`), and the table's own upkeep at `+0x1DF7560`, `+0x2B24DC0`, `+0x2B253D0` and
  `+0x2B26130`.

To confirm in the game: which lists show an opened item, and whether unfinished items appear.
The probe word `unlocks` (`ROMEVI_WORLD_PROBE`) logs the counts per kind and the first 64 ids of
no kind the game asks about.

## 11. The start and the saves

Four sites keep the game from loading or writing a story save (`docs/framework/GAME.md`, "Starting as a
continued game").

| What | Where (offset from the image base) | Notes |
|---|---|---|
| The content manager's start | `+0x1B6B6B0`; the tests of the launch kind and the save count at **`+0x1B6B6FB`** (14 bytes, `83 F8 01 75 17 83 3D C9 C0 28 08 00 7E 0E`), then `mov cl,1; mov byte [rsi+0x1B1],1; call +0x2AFD480` at `+0x1B6B709`, both ways going on at `+0x1B6B717` | Crash guard `forced-save-continue`: the continue byte set for kind 1 whatever the save count, the load-on-start call skipped. The return address of the call before it (`+0x1B6B6F9`) is outside the bytes, and no branch lands inside them. On only with the probe word `forced-save` |
| `_REQUEST_AUTO_SAVE` | handler `+0x4460FB0`; its call to the worker `+0x4481C60` at **`+0x4460FCE`** (`E8 8D 0C 02 00`) | Replaced by one that answers 0, the worker's answer while a load is pending (`+0x9DF77C0`) |
| `_REQUEST_SCRIPT_SAVE` | handler `+0x4461180`; its call to the worker `+0x44817F0` at **`+0x446119E`** (`E8 4D 06 02 00`) | The same |
| The pause menu's save and load rows | the page's function `+0x23519E0`; its call to `+0x28BBCF0` at **`+0x2351A26`** (`E8 C5 A2 56 00`) | Replaced by one that answers 0 for a save (argument 0) and passes a load on |

What the game must confirm: that with the continued start the join completes as before (the
story script waits for no load), that no story save is written (the run's save folder holds only the containers
`Player` and `SettingsProfileSettings`), and that the pause menu, the map and
the world work after it (in-game tests F1 to F4). If the story script waits for a load, the
follow-up answers its wait natives (`_SAVEGAME_HAS_PERSCHAR_LOADED`, `_SAVEGAME_IS_RESTORE_PENDING`,
`_GET_STATUS_OF_SAVEGAME_OPERATION`) as "loaded".

## 12. The table of archetype files

Read in the image file and a memory dump of this build (December 2026).

| What | Where (offset from the image base) | Notes |
|---|---|---|
| The table (`MapTypesStore`) | `+0x7C21AC8` | First streaming index at `+0x08`, places at `+0x10` and `+0x44` (7,500), in use at `+0x48` (6,308 in the dump), items of 16 bytes at `+0x38`, the bits of places in use at `+0x60`, the name index at `+0x80` |
| Its set-up | `+0x5B78F40`, called once by `+0x5B78F20`, from the list of all tables `+0x227B160` | Hashes the table's name (`0xB4419501`), asks for its size at **`+0x5B78F97`** (`E8 A4 5F 55 FF`), gives the answer to the items, the name index and the count. The byte `+0x7C21B70` says it ran |
| A table's size | `+0x50CEF40` (list, length, hash, answer without an entry) | From the game's own configuration, loaded before (`[+0xABBEEF0]`). The archetype files' entry is 7,500; the answer without one is 1 |
| The table's streaming indexes | `+0x19C2430` | Begin where the table before ends |
| The arrays for all indexes | `+0x258DF70`, called by `+0x227B160` after the last table | Sized by the sum of all tables: 1,371,604 |

A place's number and a streaming index are kept in 22 bits by all users of the table (`& 3FFFFFh`,
the table's number in the 6 bits over them; the models' list of the file they came from is a u32
too, `+0x4ED80B0`), and the list of permanent requests (`+0x1A24810`) grows. So the size may be
raised at the one call, before the set-up runs: `guards/type_files.rs` adds 16,384 places, in a game
started into a server only (a game started for the story is not patched). Cost: 16
bytes an item, 13 for the name index, a bit in use, 4 bytes and 2 bits an index, 34 bytes a place or
about 0.5 MB in all.

Limits next to it that stay: the models' pool (`CBaseModelInfo`, `[+0x98F14D0]`: 55,000 of 192
bytes, 31,145 in use in the dump) and their name index (`fwArchetypePooledMap`, `+0x76D5C98`: 60,000,
35,053 in use), both from the same configuration.

## 13. The rules at the edge of the game's world

What `guards/far_world.rs` holds off for a far map, read in the image file and a memory dump.

| What | Where (offset from the image base) | Notes |
|---|---|---|
| Whether a thrown or fired thing may be at a place | `+0x29822F0`, asked by `+0x335EF10` and twice by `+0x3B01520` | Inside the game's own limits (`+0xA9D6080`/`+0xA9D6090`: 32,768 m each way, -1,700 to 2,700 m up) and inside the box at `+0x9E71460`/`+0x9E71470`. No other code reads the box |
| That box | Set to nothing by `+0x23C2D20`, built by `+0x23D83B0` as the union of the map's parts | -16,238.5, -8,708, -2,877 to 5,552, 10,302, 2,897 in the dump |
| The bounds watcher | Pointer `+0x78B0B50`, state at `+40h`, its update `+0x28537D0` | In state 2 for 60 s it starts to kill |
| The state's setter | `+0x5BB0550`, reached only by the jump at `+0x5BB0540`, the method of a small object `{table +0x63256C0, state}` | What makes such an object on a server was not found: whether the game ever counts a player out there has to be seen in the game |

## 12. Script render targets (pages on models' screens)

`romevi_game::render_targets` detours the handlers of three natives at attach, so the framework
can tell which script render target the game puts on which entity (`dui:SetOnModelScreen`,
`docs/site/developers/world-pages.md`). The offsets and ids are the natives table's (build
1.0.2.1); a test holds them equal.

| Native | Id | Handler | Recorded |
|---|---|---|---|
| `_ALLOCATE_RENDER_TARGET` | `0x1C97BB4B57671734` | `+0x3C052D0` | the cells `(width, height, format, flag)` before, the answer (the target's id) after |
| `_UPDATE_RENDER_TARGET_ON_ENTITY` | `0x8322B5196D98C143` | `+0x3C17F90` | the cells `(entity: two cells, index, id)` |
| `_DEALLOCATE_RENDER_TARGET` | `0xB349B42239365CDF` | `+0x3C06EF0` | the cell `(id)` |

How: `callhook::chain_detour` on each handler's entry, after two checks: the native's own id
stands in the handler's first kilobyte (`natives::identifies`, as every call by handler checks
it), and the entry is either whole instructions of the forms compilers open a function with
(`render_targets::prologue`: pushes, `sub rsp`, `mov` between registers or to `[rsp+disp8]`,
`lea` of `[rsp+disp8]`; at least 5 bytes) or a runtime's jump. Any other bytes on any of the
three: none is detoured, and the log names each handler's first 14 bytes. The detours record
only while the framework listens (a claim, or `ROMEVI_SCREENS_TRACE=1`), read the cells with
guarded reads, push into a queue of 64 that is never waited for, call nothing of the game's but
the handler, and catch a panic.

The drawing (`pages/compose/model_screen.rs`) ties a target to its texture by size alone: a view
the device makes of a 2D render-target texture whose size is that of exactly one live target.

What the game must confirm (in-game checks C1-1 to C1-8 of the change that added it):

1. Each handler's first bytes pass the checks, and no runtime hook sits there (the log line
   names how each entry was).
2. The cells: the allocation's size, format and answer; the put's entity, index and id.
3. At a cash machine: one allocation per visit and its size, that the put on the entity is made
   for the machine and when (the same script frame as the allocation?), and the free at the end.
4. Whether the device makes the texture's view after the put (the page shows at once), and if
   not, whether a view made again at the game's handle shows.
5. The page's colours and orientation on the glass, and which part of the texture the glass
   shows.
6. Another target of the same size alive at the same time (a phone out at the machine, a TV near):
   neither is matched.
7. The phone's page still works.
8. A resource's stop and a switch of servers during a visit give the game's screen back.
