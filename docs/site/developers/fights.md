---
title: Fights and damage
description: How the server decides every hit, the weapon table, the rules a resource sets with Fight, and the damage and death hooks.
audience: developers
order: 19
section: The shared world
---

# Fights and damage

The server decides every hit. A player's game reports each shot or blow and what it hit; the
server judges it, takes the damage from its weapon table, applies your rules, lowers the armour
and health it keeps, and orders every game concerned to show it. **A game never names an
amount.**

## How a hit is judged

- The server checks the hit against where the target was **when the shooter saw it**, looking
  back at most [`hit_rewind_ms`](ref:setting/hit_rewind_ms) (200 ms by default, at most 1000). A
  shooter on a slow connection is not punished for it, within that limit. The shooter's game
  names the moment it drew that target at: about 60 ms back, up to 250 ms for a target whose
  own connection is poor (see [Players](players.md)), so a server whose players often have poor
  lines may raise `hit_rewind_ms` to 300.
- The server then checks what the game reported of the shot. The owner says with
  [`shot_check`](ref:setting/shot_check) what a hit that does not pass gets; a refused hit hurts
  nobody.
- Walls count only where there are boxes ([Cover](#cover)).
- A hit on a player a resource made invincible
  ([`player:SetInvincible`](ref:method/Player:SetInvincible)) or on an invincible shared ped is
  refused; explosions and fires leave an invincible player alone too.

## Hit markers

The shooter's game shows its own hit marker at the crosshair, if the player has hit markers on in the
game's settings. There is nothing to script:

- A hit on a player or a shared ped is marked **at once**, before the server has judged it: the
  answer takes a round trip, which would feel late on every shot.
- A **kill** is marked only when the server says they died.
- Whom the shooter **cannot hurt** gets no marker: a teammate while friendly fire is off, and whoever
  your resource made invincible. The server tells the game beforehand, for those it shows it.
- What your resource forbids case by case ([`Player.OnDamaged`](ref:hook/Player.OnDamaged) returns
  `false`) nobody can know beforehand: the first hit still shows a marker. The next ones on that target do
  not, until the server counts one or ten seconds pass without a hit.
- A fire marks nothing but the death. An explosion is marked when the server deals its damage.

## Armour

The server keeps each player's armour as it keeps their health: a resource sets it with
[`player:SetArmour`](ref:method/Player:SetArmour), and every hit, explosion and fire the server
deals **takes the armour first, until it is empty, and the rest comes off the health**. A hit of
40 on a player with 25 armour leaves them no armour and 15 less health. Armour never kills: at
zero health the player is dead until a spawn, a resource's or [the server's
own](#respawning-after-a-death), and a death takes the armour.

The game's own share of a blow between armour and health may differ from this rule; on a server
the server's rule is the one that counts, and the player's game is set to the server's armour
after every hit.

## Cover

Where the server owner or a resource put up boxes that block sight
([`Occluder`](ref:class/Occluder), see [Visibility](visibility.md)), a hit is also checked
against them, as the owner's [`hit_cover`](ref:setting/hit_cover) says (`log` by default,
`refuse` where it is going, `off`):

- **Unseen**: the target was not in the shooter's game's view, now or within the rewind window
  and a second before. An honest game cannot hit someone it was never sent.
- **Cover**: no line from round the shot's origin reaches the target past the boxes. Fists and
  melee are not checked for cover.

With `refuse` such a hit is refused as any other the server does not believe; with `log` it
counts and the server logs it. An explosion does not hurt a player a box shields from it, with
`log` or `refuse` alike; on doubt it hits.

A shot is heard: whoever fires is shown, through the boxes, to everyone within 250 m for a moment
after each shot, so their game can make the sound. Change how far a weapon is heard with
[`Fight.SetWeaponLoudness`](ref:function/Fight.SetWeaponLoudness) (0 to 1000 m; nil for the
server's own) and read it with [`Fight.GetWeaponLoudness`](ref:function/Fight.GetWeaponLoudness).
Like your other fight rules, it goes back to 250 m when your resource stops.

## What players see of a hit

When the server lowers a player's health, the player's game shows it as a hit the game plays
itself: the flinch, the stagger and the reaction of that weapon on that part of the body, and at
zero health the game's own death. The other games show the same hit on that player's copy. The
health afterwards is always exactly the server's, and so is the player's armour in their own game:
the game's own sums (its share of armour, a head shot's multiplier) never change them, and a hit
the server says the player survives never kills them in their game. A health a resource sets with
`player:SetHealth` is set as it is, with no hit shown.

Other players' copies also show what each player does, from what their own game reports: the
weapon in hand, their shots with a gun (drawn only: a copy's shot hurts no one, and every hit is
the server's; a thrown weapon, a launcher or the stun gun is not drawn as a bullet), punches and
melee swings, jumps, climbs and vaults, reloads, crouching, and falling to the ground. A player
who shoots from a vehicle's seat, at the wheel or as a passenger, is drawn shooting from the car
too (only the shots: nothing else of a seated player is acted out). Nothing of this is sent as an
amount or decided by a game: the server is still the referee of every hit.

## The weapon table

Each hit takes points off a 100-point health bar, scaled to the victim's own maximum:

| Weapon | Points | Weapon | Points |
| --- | --- | --- | --- |
| Unarmed | 8 | Tactical rifle | 30 |
| Melee | 20 | Sniper | 90 |
| Pistol | 25 | Machine gun | 22 |
| Revolver | 45 | Launcher | 100 |
| SMG | 18 | Thrown | 50 |
| Shotgun | 60 | Special | 30 |
| Assault rifle | 25 | Unknown weapon | 20 |

The game knows a weapon by the 32-bit hash of its `WEAPONSPEC_` name
(`Hash.Of('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')`). Every function that takes a weapon takes the
name or the hash; hooks give the hash. The list of the game's weapon names is not in these guides
yet.

## Your rules

[`Fight`](ref:class/Fight) sets the rules the server judges by:

| Function | What it does |
| --- | --- |
| [`Fight.SetWeaponDamage(weapon, damage?)`](ref:function/Fight.SetWeaponDamage) | A weapon's damage per hit, 0 to 1000 points of a 100-point bar. nil goes back to the table above. |
| [`Fight.SetWeaponAllowed(weapon, allowed)`](ref:function/Fight.SetWeaponAllowed) | Whether hits with a weapon count; `'all'` for every weapon (each one's own setting is forgotten). |
| [`Fight.SetWeaponFireRate(weapon, perSecond?)`](ref:function/Fight.SetWeaponFireRate) | The most shots a second that count, up to 30. nil takes your limit away. |
| [`Fight.SetWeaponRange(weapon, metres?)`](ref:function/Fight.SetWeaponRange) | How far hits count, up to 1500 m. nil takes your limit away. |
| [`Fight.SetFriendlyFire(enabled)`](ref:function/Fight.SetFriendlyFire) | Whether players of the same team hurt each other. On until a resource turns it off. |

A player's team is set on the player: [`player:SetTeam(team)`](ref:method/Player:SetTeam), a name,
or nil for none ([`player:GetTeam()`](ref:method/Player:GetTeam) reads it).

```lua
Fight.SetFriendlyFire(false)
Fight.SetWeaponDamage('WEAPONSPEC_PISTOL_SERVICE_DEFAULT', 40)

Player.OnJoining(function(player)
    player:SetTeam(player.Id % 2 == 0 and 'red' or 'blue')
end)
```

A rule belongs to the resource that set it last, and goes back to the default when that resource
stops: the weapon's damage to the table, friendly fire on, its teams removed.

A player's health can also be set directly with [`player:SetHealth(health)`](ref:method/Player:SetHealth)
(see [Players](players.md#health)).

## Your own weapons

[`Weapon.Define`](ref:function/Weapon.Define) makes a weapon of your own from one of the game's:
the game holds and fires the base weapon (its model, its place in the weapon wheel, its sounds),
and the referee takes your weapon's values for the player you give it to.

```lua
local heavy = Weapon.Define('heavy_service_pistol', {
    base = 'WEAPONSPEC_PISTOL_SERVICE_DEFAULT',
    label = 'Heavy service pistol',
    damage = 40,     -- points of a 100-point bar; left out: the base weapon's
    range = 60,      -- metres; a hit farther away is refused
    headshot = 2.5,  -- a hit on the head takes damage x 2.5
})

Command.Register('heavy', function(player)
    if player then player:GiveWeapon(heavy) end
end)
```

- [`player:GiveWeapon`](ref:method/Player:GiveWeapon) takes the `Weapon` (or its name);
  [`player:GetWeapon`](ref:method/Player:GetWeapon) gives it back.
- [`weapon:SetDamage`](ref:method/Weapon:SetDamage), [`SetRange`](ref:method/Weapon:SetRange) and
  [`SetHeadshot`](ref:method/Weapon:SetHeadshot) change it for everyone who holds it.
- Only players' shots take a defined weapon's values; peds fire the game's weapons.
- `clip`, `fireRate` and `recoil` are refused for now: this version of the game has no verified way
  to apply them.
- Definitions and who holds them go when the resource stops.
- A defined weapon takes attachments as the game's weapon it is based on does
  ([weapon attachments](players.md#weapon-attachments)). They change how it looks; its damage and
  range stay the definition's.

## Damage and deaths

[`Player.OnDamaged`](ref:hook/Player.OnDamaged) is asked every time the server is about to lower
a player's armour or health (a hit, an explosion or a fire), with a
[`PlayerHit`](ref:shape/PlayerHit) table. Return `false` or call
[`Event.Cancel()`](ref:function/Event.Cancel) to refuse it: their armour and health stay, and no
game shows the damage. One refusal is enough; every handler still runs, and
a handler that waits before it answers has allowed.

| Field | What it is |
| --- | --- |
| `attacker` | The [`Player`](ref:class/Player) or [`Ped`](ref:class/Ped) who hit them; nil for nobody (a fall, a fire nobody started). |
| `weapon` | The weapon's 32-bit hash; 0 for none. |
| `damage` | The health taken, in the game's units: what the armour did not take. |
| `health` | Their health after it, if it stands. |
| `armourDamage` | The armour taken, in the game's units; 0 when they had none. |
| `armour` | Their armour after it, if it stands; 0 when the hit kills. |
| `bone` | The game's tag of the bone hit; 0 when unknown. |
| `part` | The body part of that bone; nil when unknown. |
| `cause` | `'explosion'` or `'fire'` for those; nil for a hit. |

[`Player.OnDied`](ref:hook/Player.OnDied) hears a death, with a [`PlayerDeath`](ref:shape/PlayerDeath)
table:

| Field | What it is |
| --- | --- |
| `killer` | The `Player` or `Ped` who killed them; nil for nobody. |
| `weapon` | The killing weapon's 32-bit hash; 0 for none. |
| `bone` | The killing blow's bone tag; 0 when unknown. |
| `part` | The killing blow's body part; nil when unknown. |

- `killer` is the last player whose hit took health or armour from them in the 10 seconds
  before (a hit that took nothing never takes the kill), or nil when their own world
  killed them (a fall, drowning) or a resource did (`player:SetHealth(0)`).
- A killer who has left the server since is still named: `killer` is then a player who left, as
  [`Player.OnLeft`](ref:hook/Player.OnLeft) hands over. Its properties (`Id`, `Name`,
  `Account`) still read; its methods find nothing (`killer:IsConnected()` is false). The same
  goes for `attacker` in `Player.OnDamaged`, and for the peds' hooks below.
- A death takes the player's armour; the weapon the server gave stays (see
  [Players](players.md#armour-and-the-weapon)).

```lua
Player.OnDied(function(player, death)
    if death.killer and death.killer ~= player then
        print(death.killer, 'killed', player.Name)
    end
end)
```

**A player or a ped?** A `killer` or an `attacker` is either. [`Player.Is`](ref:function/Player.Is)
and [`Ped.Is`](ref:function/Ped.Is) tell them apart, for a rule that is only about players:

```lua
local kills = {}

Player.OnDied(function(player, death)
    if Player.Is(death.killer) and death.killer ~= player then
        kills[death.killer] = (kills[death.killer] or 0) + 1
        print(death.killer.Name, 'has', kills[death.killer], 'kills')
    end
end)
```

## Where a hit landed: `bone` and `part`

Every damage and every death says which bone of the victim was hit, and which part of the body
that bone belongs to.

- **`bone`** is the game's tag for the bone: the hash of the bone's name in the game's ped
  skeleton. `SKEL_Head` is `0x34C53E77`. It is `0` when no hit landed (an explosion, fire, a fall,
  a resource setting the health to 0) or when the game could not tell which bone it was.
- **`part`** is one of twelve words, so you need no tags at all: `'head'`, `'neck'`, `'torso'`,
  `'pelvis'`, `'leftArm'`, `'rightArm'`, `'leftHand'`, `'rightHand'`, `'leftLeg'`, `'rightLeg'`,
  `'leftFoot'`, `'rightFoot'`. It is nil when the bone is `0` or not one of the skeleton's.
- On a death, `bone` and `part` are the killing blow's.

**The server names the part.** The shooter's game sends only the bone's tag; the server looks the
tag up in its own table of the skeleton's bones. A game never says which part it hit, so it cannot
claim a headshot the tag does not give.

| `part` | Bones |
| --- | --- |
| `head` | `SKEL_Head`, `SKEL_Jaw` |
| `neck` | `SKEL_Neck0` to `SKEL_Neck5` |
| `torso` | `SKEL_Spine_Root`, `SKEL_Spine0` to `SKEL_Spine6`, both clavicles |
| `pelvis` | `SKEL_Pelvis` |
| `leftArm`, `rightArm` | the upper arm and forearm of that side, and their roll bones |
| `leftHand`, `rightHand` | the hand and every finger bone of that side |
| `leftLeg`, `rightLeg` | the thigh and calf of that side, and the thigh's roll bone |
| `leftFoot`, `rightFoot` | the foot and toe bones of that side |

`SKEL_ROOT`, the root of the whole skeleton, is no part: a hit the game gives it has `part` nil.

A headshot rule: a hit to the head takes the rest of the victim's health.

```lua
Player.OnDamaged(function(player, hit)
    if hit.part == 'head' and hit.attacker and hit.health > 0 then
        player:SetHealth(0)
    end
end)
```

No damage near the spawn: a hit there is refused.

```lua
local spawn = Vector3(-990.0, -2700.0, 20.0)

Player.OnDamaged(function(player, hit)
    if player:GetPosition():Distance(spawn) < 30.0 then
        return false
    end
end)
```

`player:SetHealth(0)` is nobody's kill, so the death it causes has no killer and no bone. To
count headshots, listen to deaths a hit dealt:

```lua
Player.OnDied(function(player, death)
    if death.part == 'head' and death.killer then
        print(death.killer, 'shot', player.Name, 'in the head')
    end
end)
```

The bone is read in the shooter's game, where the hit happens; like the rest of the fight it is
**not tried in the game yet**.

## Shots and aiming

The server hears every shot and blow a player's game reports, and what they aim at:

| Entry | Returns | What it is |
| --- | --- | --- |
| [`Player.OnShot(fn)`](ref:hook/Player.OnShot) | `Handler` | `fn(player, shot)`: they fired or struck. Heard for every shot the server takes, before the referee judges it and whatever it decides. Does not ask. |
| [`player:IsAiming()`](ref:method/Player:IsAiming) | `boolean` | Their last movement sample said they aim. |
| [`player:GetAimPosition()`](ref:method/Player:GetAimPosition) | `Vector3?` | The point in the world they aim or shoot at; nil while they do neither. |
| [`player:GetAimTarget()`](ref:method/Player:GetAimTarget) | `Player\|Ped\|Vehicle\|Object?` | The shared thing they aim at; nil for nothing, the map, or something only their game has (a street ped). |
| [`Player.OnAimingAt(fn)`](ref:hook/Player.OnAimingAt) | `Handler` | `fn(player, target, previous)`: what they aim at changed; `target` is nil when they aim at nothing shared or stopped. |

`shot` is a [`PlayerShot`](ref:shape/PlayerShot): `weapon` (its hash), `origin` and `direction`
(`Vector3`s), `hit` (whether their game says it hit someone), `target` (the `Player` or `Ped` it
says it hit, or nil), `position` (where, or nil), and `bone` and `part` as in a hit. All of it is
the game's word, as an explosion a game reports is. The damage is still
[`Player.OnDamaged`](ref:hook/Player.OnDamaged)'s and [`Ped.OnDamaged`](ref:hook/Ped.OnDamaged)'s:
`OnShot` hears a shot the referee then refuses too. It is not heard for the shots of peds a
player's game simulates, from a spectator, or from a player out of the world.

What a player aims at comes from their game, which says what it points at. It is something near
them in their routing bucket, and it is let go when they stop aiming, die, despawn, or the target
goes.

```lua
Player.OnAimingAt(function(player, target, previous)
    if Player.Is(target) and target:GetTeam() == player:GetTeam() then
        print(player.Name .. ' is aiming at a teammate')
    end
end)

Player.OnShot(function(player, shot)
    if shot.part == 'head' then print(player.Name .. ' went for the head') end
end)
```

### In one game: the natives

Inside one player's game, an [in-game function](in-game-functions.md) can read shots and aim
itself, every frame, with the game's natives. The framework itself reads these two each frame:

| Native | What it answers |
| --- | --- |
| `PED.IS_PED_SHOOTING(ped)` | True in the frames a shot leaves the ped's weapon. |
| `PLAYER.IS_PLAYER_FREE_AIMING(player)` | The local player aims. |

The game has more natives on shots and aim (what the player aims at, lock-on, when the ped last
shot, bullets in an area); which of them answer in this game is still being checked, so they are
not listed here yet. A loop that calls a native every frame in every game also spends the reports
a second all of a resource's functions share: for what the server should know, use the hooks
above.

A crosshair that lights up while the player aims, with the resource's page in their game drawing
it from the message:

```lua
local crosshair = InGameFunction(function()
    local aiming = false
    while true do
        local now = Native.Player.IS_PLAYER_FREE_AIMING(Native.Player.PLAYER_ID())
        if now ~= aiming then
            aiming = now
            Nui.Send({ crosshair = aiming })
        end
        Thread.Wait(0)
    end
end)

Player.OnSpawned(function(player)
    crosshair:Run(player)
end)
```

## Respawning after a death

By default the server does it. A dead player sees the game's own death screen and comes back by
themselves 8 seconds later, near where they died or at the nearest of the owner's respawn points
([`death_system`](ref:setting/death_system), [`death_respawn_ms`](ref:setting/death_respawn_ms),
[`death_respawn_points`](ref:setting/death_respawn_points)). Health is full again, armour is gone
as after any death, and weapons and money stay.

**Your resource always wins.** Any [`player:Spawn`](ref:method/Player:Spawn) for a dead player ends
the server's wait, so nobody is spawned twice: a revive is a spawn where they lie, and a spawn
elsewhere is a respawn. A handler runs as its own thread, so it can wait first:

```lua
Player.OnDied(function(player, death)
    Thread.Wait(5000)
    player:Spawn(Vector4(-990.0, -2700.0, 20.0, 90.0))
end)
```

**A game mode with deaths of its own** (a downed state, a spectator round, a wait longer than the
server's) says so, and the server leaves the dead alone:

```lua
-- Everyone in the main world. The rule ends when your resource stops.
Bucket.Get(0):SetGameSystem('death_system', false)
```

Set it for the buckets your mode uses, or for one player with
[`player:SetGameSystem`](ref:method/Player:SetGameSystem). With it off there is no death screen
either, and a dead player stays dead until you spawn them. **Without this line, a mode that waits
longer than the server finds its players already back.**

| When a player dies | What the server's respawn does |
| --- | --- |
| In a vehicle, in the water or falling | They come back on foot where they last walked, 25 to 300 metres away; without such a place at the last spawn a resource gave them |
| Again, within 10 seconds of coming back | They come back at the last spawn a resource gave them |
| While carried or fastened | The spawn lets them go, as every spawn does |
| And loses the connection | The wait goes on, and they come back once their game is in the world again |
| And leaves | Nothing: the wait ends with the seat |
| While they spectate | It waits until they no longer do |
| And your resource takes them out with `player:Despawn` | Nothing: they are yours |

The automatic respawn is **not checked in the game yet**.

A spawn brings the player back with full health. A player who left during the wait is no
problem: `player:Spawn` then does nothing and returns `false`.

## Health the server keeps

The server keeps each player's health. It takes a game's own report only downward, and lets it
rise by at most 5 points a second, so a game cannot heal itself at once. A spawn puts the player
back to full health, and [`player:SetHealth`](ref:method/Player:SetHealth) sets it at once.
While a player is invincible, a lower health their game reports is not taken at all.

The armour is the server's alone: the game never reports it, so only
[`player:SetArmour`](ref:method/Player:SetArmour), the server's damage and a death change it. A
spawn keeps it.

## Peds

Shared peds are hurt and killed by the same rules. [`Ped.OnDamaged`](ref:hook/Ped.OnDamaged)
hands over a [`PedHit`](ref:shape/PedHit) (`attacker`, `weapon`, `damage`, `health`,
`armourDamage`, `armour`, `bone`, `part`) and [`Ped.OnDied`](ref:hook/Ped.OnDied) a
[`PedDeath`](ref:shape/PedDeath) (`killer`, `weapon`, `bone`, `part`), with the same meaning as a
player's: an `attacker` or a `killer` who has left the server since is still named, as a player
who left. A ped's armour is the server's as a player's is: [`ped:SetArmour`](ref:method/Ped:SetArmour)
sets it, a hit takes it first, until it is empty, and the rest comes off its health, and a death
takes it. See [Peds and objects](peds-and-objects.md).

```lua
Ped.OnDied(function(ped, death)
    if death.killer then
        print(death.killer, 'killed', ped)
    end
end)
```

## Engine hooks: who can hurt whom

A game reports its player's hits (and the explosions, launches and fires that start in it) only
with its **engine hooks** on. The launcher turns them on; while they are tried in the game they
are off by default. Each game tells the server whether its engine hooks are on.

- **Engine hooks on:** the game reports what its player hit. A stand-in cannot be hurt in the game
  that shows it, nor hurt anyone there. The game withholds the explosion and fire damage it would
  do its own player; the server's orders are their harm.
- **Engine hooks off:** the game reports nothing, so its player hurts no other player. Its player
  is still hurt by the hits others report, and by their own world: falls, drowning, and fire,
  which the game burns them with itself.

The engine hooks and the server's hit judgement are built, and **not tried in the game yet**.

## A complete example

The `arena` example resource that comes with the server is a team deathmatch on these rules: two
teams, a spawn where nothing explodes or burns, friendly fire off, a stronger revolver, and respawns five
seconds after a death.
