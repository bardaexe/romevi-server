---
title: Peds, objects, doors and pickups
description: Shared peds with their health, weapons, groups and orders; objects; pickups; and the doors of the map that the server keeps locked.
audience: developers
order: 21
section: The shared world
---

# Peds, objects, doors and pickups

Resources create peds (people the server keeps), objects (props) and pickups on the server, and
every player shares them. They are entities, as vehicles are: ids from 1048576, a game that
simulates them, the same rules for leaving the world, and the same [`Entity`](ref:class/Entity)
methods for place, lifetime and deletion (see [Vehicles](vehicles.md)). Doors are not entities:
they are doors of the map that the server keeps locked or unlocked.

None of this has been tried in the game yet.

## Peds

A [`Ped`](ref:class/Ped) is a shared ped the server keeps: its health, armour, weapon and task.

```lua
Command.Register('guard', function(player)
    if not player then return end
    local guard = Ped.Create('s_m_x_aa_securityguard_00', Vector3(-990.0, -2700.0, 20.0), 90.0)
    guard:SetMaxHealth(300)
    guard:SetHealth(300)
    guard:GiveWeapon('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')
    guard:Wander()
end)
```

| Call | Returns | Meaning |
| --- | --- | --- |
| [`Ped.Create(model, position, heading?)`](ref:function/Ped.Create) | `Ped` | A new ped with all its health. Raises at the entity limit, or when the place is off the map. |
| [`Ped.CreateInVehicle(model, vehicle, seat?)`](ref:function/Ped.CreateInVehicle) | `Ped` | A new ped already seated, in the driver's seat if `seat` is left out. Raises when the seat is taken. |
| [`Ped.Get(id)`](ref:function/Ped.Get) | `Ped?` | The ped with this id. |
| [`Ped.All()`](ref:function/Ped.All) | `Ped[]` | Every shared ped, by id. |

`model` is the model's name or its 64-bit key ([`Hash.Model(name)`](ref:function/Hash.Model)).
The game of the nearest player within 150 m simulates a ped, and keeps it until that player is
80 m away. That game moves it, carries out its orders, and reports its place. The other games
show a copy. A game that stops answering loses its peds to another nearby, or they wait where they
are until one can take them (see
[Who made it, and who simulates it](vehicles.md#who-made-it-and-who-simulates-it)).

### Health, armour and weapon

The server keeps a ped's health and armour. A player's hit on a ped, and a ped's hit on a player or
another ped, are judged as hits between players are (see [Fights and damage](fights.md)): the
weapon table's points, scaled to the ped's maximum. Friendly fire applies. The ped's armour takes
a hit first, until it is empty, and the rest comes off its health, as a player's does; a death
takes the armour. Every game that shows the ped is set to the server's armour. The ped's own
game decides how it fights (aim, cover, when to shoot); the server decides what its hits do.

| Method | Returns | Meaning |
| --- | --- | --- |
| [`ped:GetHealth()`](ref:method/Ped:GetHealth), [`ped:SetHealth(health)`](ref:method/Ped:SetHealth) | `number?`; `boolean, reason?` | Its health, 0 to 1000 and at most its maximum. 0 kills it, and that kill is nobody's. A dead ped stays dead: setting its health answers `false, 'dead'` (bring it back with `ped:Revive`). |
| [`ped:GetMaxHealth()`](ref:method/Ped:GetMaxHealth), [`ped:SetMaxHealth(max)`](ref:method/Ped:SetMaxHealth) | `number?`; `boolean, reason?` | Its maximum health, 1 to 1000. |
| [`ped:GetArmour()`](ref:method/Ped:GetArmour), [`ped:SetArmour(armour)`](ref:method/Ped:SetArmour) | `number?`; `boolean, reason?` | Its armour, 0 to 100: the server's, which hits take first. |
| [`ped:IsDead()`](ref:method/Ped:IsDead) | `boolean` | Whether it is dead or dying. |
| [`ped:Revive(health?)`](ref:method/Ped:Revive) | `boolean, reason?` | Brings a dead ped back to life, with `health` (1 to 1000; its maximum when left out). A ped that is not dead answers `false, 'alive'`. |
| [`ped:IsInvincible()`](ref:method/Ped:IsInvincible), [`ped:SetInvincible(on)`](ref:method/Ped:SetInvincible) | `boolean`; `boolean, reason?` | Whether hits leave its health alone. |
| [`ped:IsFrozen()`](ref:method/Ped:IsFrozen), [`ped:SetFrozen(on)`](ref:method/Ped:SetFrozen) | `boolean`; `boolean, reason?` | Whether it is held in place. |
| [`ped:GiveWeapon(weapon)`](ref:method/Ped:GiveWeapon) | `boolean, reason?` | Puts a weapon in its hands, by its `WEAPONSPEC_` name or its hash. A ped holds one weapon: this one replaces the one before. |
| [`ped:RemoveWeapon()`](ref:method/Ped:RemoveWeapon) | `boolean, reason?` | Takes it. |
| [`ped:GetWeapon()`](ref:method/Ped:GetWeapon) | `integer?` | The hash of the weapon it holds. |

A value out of range is a mistake and raises. A dead ped lies there for
[`ped_dead_remove_seconds`](ref:setting/ped_dead_remove_seconds) (60 unless the owner changes it;
`0` for ever), then leaves the world. `ped:SetLifetime('forever')` keeps it.

#### Reviving

[`ped:Revive(health?)`](ref:method/Ped:Revive) brings a dead ped back in every game. It gets up
where it lies, with the health you give (its maximum when you give none) and no armour, and stands
still: its task is gone, so give it a new one. Revived, it no longer counts towards
`ped_dead_remove_seconds`; if it dies again, its time starts again. Its next death is nobody's kill
until someone hurts it again. [`Ped.OnRevived`](ref:hook/Ped.OnRevived) follows, in every resource.
Each game that shows the ped makes its copy again, alive, so it stands up at once rather than
getting up from the ground.

```lua
local post = Vector3(-990.0, -2700.0, 20.0)

Ped.OnDied(function(ped)
    Thread.Create(function()
        Thread.Wait(10000)
        if ped:Revive(100) then
            ped:GoTo(post)
        end
    end)
end)
```

### Skins

A ped can wear a skin, as a player does: a skin of the ped's own model, its pieces and their
colours ([`Wardrobe`](ref:class/Wardrobe) lists what a model can wear). The server keeps it, and
every game that has the ped dresses its copy in it, so every player sees the same person; a game
that sees the ped later is given it too. A new skin replaces the one before; the skin goes with
the ped. A skin of another model raises: create the ped with the skin's model.

A ped keeps its old skin on until the new one is ready, a few seconds, and then changes in one
frame: its place, health, seat, weapon and attachments stay, and an animation goes on where it was.
Its task starts again. A ped that is falling, climbing or getting in or out of a vehicle
changes when that is over; a dead ped keeps what it died in.

| Method | Returns | What it does |
| --- | --- | --- |
| [`ped:SetSkin(skin)`](ref:method/Ped:SetSkin) | `boolean, reason?` | Dresses it in `skin` in every game. `gone`. |
| [`ped:GetSkin()`](ref:method/Ped:GetSkin) | `Skin?` | The skin a resource gave it, nil for none. |
| [`ped:ClearSkin()`](ref:method/Ped:ClearSkin) | `boolean, reason?` | Takes the skin away: the ped wears its model's own look again, in every game. |

```lua
-- A guard dressed as the player who asks for one.
Command.Register('guard', function(player)
    if not player then return end
    local skin = player:GetSkin()
    if not skin then return print('Wear a skin first') end
    local guard = Ped.Create(skin.model, player:GetPosition())
    guard:SetSkin(skin)
end)
```

### Seats

| Method | Returns | Meaning |
| --- | --- | --- |
| [`ped:GetVehicle()`](ref:method/Ped:GetVehicle), [`ped:GetSeat()`](ref:method/Ped:GetSeat) | `Vehicle?`, `integer?` | The vehicle it sits in, and the seat. |
| [`ped:PutInVehicle(vehicle, seat?)`](ref:method/Ped:PutInVehicle) | `boolean, reason?` | Seats it at once, in the driver's seat if `seat` is left out. [`'taken'`](ref:reason/taken) when someone has the seat, [`'bucket'`](ref:reason/bucket) when the vehicle is in another routing bucket. |

Seats are the game's numbers: `-1` the driver's, `0` to `15` the passengers'.
[`Vehicle.OnPedLeft`](ref:hook/Vehicle.OnPedLeft) hears a ped leave a seat.

### Orders

A ped has one task at a time: a new order replaces the one before. The game of the player who
simulates the ped carries it out. Each order returns `true`, or `false, reason`:
[`'dead'`](ref:reason/dead) for a dead ped, [`'taken'`](ref:reason/taken) when the seat it was
told to take is someone else's, [`'bucket'`](ref:reason/bucket) when its target is in another
routing bucket, [`'in-vehicle'`](ref:reason/in-vehicle) when it sits in a vehicle and the order
is one on foot.

| Order | The ped |
| --- | --- |
| [`ped:StandStill()`](ref:method/Ped:StandStill) | Stands where it is. |
| [`ped:Wander()`](ref:method/Ped:Wander) | Walks around as the streets' people do. |
| [`ped:GoTo(position, speed?)`](ref:method/Ped:GoTo) | Goes there by whatever way it finds. `speed` 1 walks (the default), 2 runs. |
| [`ped:Follow(target, distance?, speed?)`](ref:method/Ped:Follow) | Follows a player, a ped or a vehicle, `distance` metres behind (1 if left out, at most 300), until another order. |
| [`ped:FollowAtOffset(target, offset, speed?)`](ref:method/Ped:FollowAtOffset) | Follows keeping to an offset from the target: a `Vector3` of metres to its right, ahead of it and above it. |
| [`ped:EnterVehicle(vehicle, seat?)`](ref:method/Ped:EnterVehicle) | The seat is the ped's at once (refused when someone has it), and it gets in. |
| [`ped:LeaveVehicle()`](ref:method/Ped:LeaveVehicle) | Gets out. `false` with no reason when it sits in none. |
| [`ped:TurnTo(heading)`](ref:method/Ped:TurnTo) | Turns on the spot to face `heading` (degrees, the game's heading), then stands. |
| [`ped:RideWith(player)`](ref:method/Ped:RideWith) | Goes with a player until another order: after them on foot, and along in a free passenger seat of the vehicle they are in; it gets out when they do. |
| [`ped:PlayAnimation(dictionary, name, options?)`](ref:method/Ped:PlayAnimation) | Plays an animation clip, by the game's dictionary and clip names. |
| [`ped:Attack(target)`](ref:method/Ped:Attack) | Fights a player or another ped. |
| [`ped:Flee(target)`](ref:method/Ped:Flee) | Runs away from a player or another ped, on foot, until another order. [`'gone'`](ref:reason/gone) when nobody by that id is here. |
| [`ped:Cower()`](ref:method/Ped:Cower) | Crouches where it stands, afraid, until another order. |
| [`ped:ClearTask()`](ref:method/Ped:ClearTask) | Stops what it does: it stands still. |
| [`ped:GetTask()`](ref:method/Ped:GetTask) | Returns its task's name, its number, and whether it ended; nil before its first order. |

The task names are `'stand'`, `'wander'`, `'goTo'`, `'follow'`, `'enterVehicle'`,
`'leaveVehicle'`, `'animation'`, `'combat'`, `'turn'`, `'ride'`, `'flee'` and `'cower'`. The
number counts the orders the ped was given, so a handler can tell this order from the one before.

Tasks that end (going to a point, getting in or out, an animation, a turn) raise
[`Ped.OnTaskEnded`](ref:hook/Ped.OnTaskEnded). Standing, wandering, following, riding,
fighting, fleeing and cowering go on until another order.
[`entity:SetPosition`](ref:method/Entity:SetPosition) on a ped that wanders, goes somewhere,
follows, rides or flees ends that order: the ped stands where it was put, so a resource can place
it exactly (on a seat for a sitting clip, at a counter).

Every player near sees a ped cower, whichever game moves it. If the one it flees
from leaves, give it another order: a game that takes the ped over then has nobody to run it from,
and it stands.

A ped that flees or cowers needs its feet on the ground: in a vehicle the order answers
`false, 'in-vehicle'`; get it out first ([`ped:LeaveVehicle`](ref:method/Ped:LeaveVehicle)).
Surrendering is an animation of the game's: `ped:PlayAnimation('gameplay@interaction_ped@surrender@idle',
'idle', { flags = 1 })` holds the hands in front of the chest until another order. For arms held up
high, play the clip `loop` of `gameplay@locomotion@male_type@arrest@handsup@unarmed@normal` (or
`female_type`) the same way (not checked on a ped yet).

A riding ped's seat is the server's: the game that simulates the ped finds a free passenger seat
in the player's vehicle, the server gives it, and every game shows the ped there. A vehicle with
no free seat leaves the ped outside, following. When another game takes over a ped, it starts the task again unless it
ended. A speed is 0 to 65; a value out of range is a mistake and raises.

```lua
Ped.OnTaskEnded(function(ped, task, number)
    if task == 'goTo' then
        print(ped, 'reached its point; order', number)
        ped:Wander()
    end
end)
```

### Fights: styles and falls

| Call | Returns | Meaning |
| --- | --- | --- |
| [`ped:SetFightStyle(style?)`](ref:method/Ped:SetFightStyle) | `boolean, reason?` | How it fights hand to hand: a fight style's name or its 32-bit hash; nil gives it its own back. |
| [`ped:GetFightStyle()`](ref:method/Ped:GetFightStyle) | `integer?` | The style's hash a resource gave it, or nil when it fights its own way. |
| [`ped:KnockDown(duration)`](ref:method/Ped:KnockDown) | `boolean, reason?` | It falls, lies for `duration` milliseconds (250 to 10000) and gets up by itself. |

A fight style is the server's: every game that shows the ped gives it the style, and gives it
again when it makes the ped again. A player with an older ROME VI sees the ped fight its own way.
A dead ped keeps its style. The
names of the game's fight styles are not listed yet; a style's hash can be read in a game with
the native `PED._GET_PED_BRAWLING_STYLE`, and that number given to `SetFightStyle`.

A fall is not a task: the ped's task stays as it is, and once the ped is up it goes on with it.
A task given while it is down starts once it is up. `KnockDown` answers
[`'gone'`](ref:reason/gone), [`'dead'`](ref:reason/dead),
[`'in-vehicle'`](ref:reason/in-vehicle) for a ped that sits in a vehicle,
[`'down'`](ref:reason/down) while it is still down from the last fall (nothing changes), and
[`'unsupported'`](ref:reason/unsupported) when no game simulates the ped or the game that does
cannot make a ped fall: its player has an older ROME VI. Nothing falls then, so write the resource
so that it does without the fall. A `duration` that is not a whole number from 250 to 10000 is a
mistake and raises.

```lua
Command.Register('trip', function(player)
    if not player then return end
    local ped = Ped.Create('s_m_x_aa_securityguard_00', Vector3(-985.0, -2695.0, 20.0))
    local ok, why = ped:KnockDown(3000)
    if not ok then
        print('the guard stays on its feet:', why)
    end
end)
```

### Animations

`ped:PlayAnimation` takes the game's own dictionary and clip names (1 to 128 bytes each), and an
[`AnimationOptions`](ref:shape/AnimationOptions) table:

| Field | Meaning |
| --- | --- |
| `duration` | Milliseconds; as long as the clip lasts if left out. |
| `flags` | The game's animation flags, passed as they are: looping 1, hold the last frame 2, not interruptible 4, additive 8; [every flag](/natives/values/anim-flags). |
| `aiFlags` | The game's flags for the animation task, passed as they are. 1 plays the clip as a secondary task, beside what the ped is doing; [every flag](/natives/values/anim-ai-flags). 0 if left out. |
| `ikFlags` | The game's IK flags for the clip, passed as they are: `0x8000` is the game's upper-body flag; [every flag](/natives/values/anim-ik-flags). 0 if left out. |
| `blendInDuration`, `blendOutDuration` | How long the clip takes to blend in, and to blend out when it ends: 0 to 10000 milliseconds, 125 each if left out. |

Every player near sees the clip, a player who comes later too, and it goes on when another player's
game takes the ped over. For one who comes in the middle the clip starts from its beginning, so for
something that lasts use a looping clip (`flags = 1`).

In this example `'your@dictionary'` and `'your_clip'` are placeholders: put the game's names of
a dictionary and one of its clips in their place.

```lua
Command.Register('wave', function(player)
    if not player then return end
    local ped = Ped.Create('s_m_x_aa_securityguard_00', Vector3(-985.0, -2695.0, 20.0))
    ped:PlayAnimation('your@dictionary', 'your_clip', { duration = 5000, flags = 1 })
end)
```

[Emotes and item animations](emotes-and-item-animations.md) lists more of the game's clips.

### Relationship groups

How groups of peds feel about each other is a [`RelationshipGroup`](ref:class/RelationshipGroup).
Groups and feelings are the server's: every game applies them. Players are in the group
`PLAYER`, which is always there.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`RelationshipGroup.Create(name)`](ref:function/RelationshipGroup.Create) | `RelationshipGroup` | A new group, or the one of that name. The name is 1 to 64 letters, digits and underscores. |
| [`RelationshipGroup.Get(name)`](ref:function/RelationshipGroup.Get) | `RelationshipGroup?` | By name, the group once a resource made it. By 32-bit hash, always a group: one no resource made is one of the game's own. |
| [`group.Name`](ref:property/RelationshipGroup.Name), [`group.Hash`](ref:property/RelationshipGroup.Hash) | `string`, `integer` | Its name (`''` for one of the game's own known by its hash), and its 32-bit hash as natives want it. |
| [`group:SetFeeling(other, feeling)`](ref:method/RelationshipGroup:SetFeeling) | `boolean, reason?, holder?` | How this group feels about another, one way: `'companion'` (fights at its side), `'respect'`, `'like'`, `'neutral'`, `'dislike'` or `'hate'` (attacks it on sight). |
| [`group:GetFeeling(other)`](ref:method/RelationshipGroup:GetFeeling) | `string?` | That feeling, or nil when none was set. |
| [`group:ClearFeeling(other)`](ref:method/RelationshipGroup:ClearFeeling) | `boolean, reason?, holder?` | Forgets it; whether one was set. Every game puts back what it had. |
| [`ped:GetGroup()`](ref:method/Ped:GetGroup), [`ped:SetGroup(group)`](ref:method/Ped:SetGroup) | | A ped's group. `SetGroup` takes a group, a group's name (and makes the group when there is none) or a hash. |

`other` is a group, a group's name or a group's 32-bit hash.

```lua
local guards = RelationshipGroup.Create('COMPOUND_GUARDS')
guards:SetFeeling('PLAYER', 'hate')

Command.Register('ambush', function(player)
    if not player then return end
    local ped = Ped.Create('s_m_x_mc_tacticalheavy_00', Vector3(-1000.0, -2710.0, 20.0))
    ped:SetGroup(guards)
    ped:GiveWeapon('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')
end)
```

**A feeling is your resource's.** The resource that set a feeling is the only one that changes
or clears it: another resource's `SetFeeling` or `ClearFeeling` answers `false, 'held'` and the
name of the resource that holds it. When your resource stops, its feelings go, and so do the
groups no other resource uses. Every game then puts back what it had: a gang of the game's own
fights and flees as it did before you changed it, and a group only your resource made leaves the
game. A player who leaves the server, or goes to another, gets the game's own feelings back too.

**The game's own groups.** The game's people are in groups of its own, such as its gangs. Name
one by its 32-bit hash: `RelationshipGroup.Get(hash)` gives it, with the name `''`. A game sets a
feeling between two of its own groups once it has read what the game had between them, from one
of each group near the player: until someone of that group is near, the feeling waits. The group
other players are in (`romevi_other_players`) is the games' own, and every call refuses it.

The game does not tell the server which group one of its people is in. Read it in a player's
game with an [in-game function](in-game-functions.md), here for the ped the player aims at:

```lua
local aimedGroup = InGameFunction(function()
    local aiming, ped = Native.Player.GET_ENTITY_PLAYER_IS_FREE_AIMING_AT(Native.Player.PLAYER_ID(),
        Native.Out('entity'))
    if not aiming or not ped then return nil end
    return Native.Ped.GET_PED_RELATIONSHIP_GROUP_HASH(ped)
end)

Command.Register('feud', function(player)
    if not player then return end
    local hash = aimedGroup:Run(player):Await()
    if hash then
        RelationshipGroup.Get(hash):SetFeeling('PLAYER', 'hate')
    end
end)
```

### Hooks

| Hook | Handler | When |
| --- | --- | --- |
| [`Ped.OnDamaged(fn)`](ref:hook/Ped.OnDamaged) | `fn(ped, hit)` | The server lowered its armour or health. `hit` is a [`PedHit`](ref:shape/PedHit). |
| [`Ped.OnDied(fn)`](ref:hook/Ped.OnDied) | `fn(ped, death)` | It died. `death` is a [`PedDeath`](ref:shape/PedDeath). |
| [`Ped.OnTaskEnded(fn)`](ref:hook/Ped.OnTaskEnded) | `fn(ped, task, number)` | Its task ended: the task's name and number, as `ped:GetTask()` gives them. |
| [`Ped.OnRevived(fn)`](ref:hook/Ped.OnRevived) | `fn(ped)` | A resource brought it back to life (`ped:Revive`). |

| Field | `PedHit` | `PedDeath` |
| --- | --- | --- |
| `attacker` / `killer` | The `Player` or `Ped` who hit it, or nil. | The `Player` or `Ped` who killed it, or nil. |
| `weapon` | The weapon's hash. | The weapon's hash; 0 unknown. |
| `damage` | The health it took: what the armour did not take. | |
| `health` | The health left. | |
| `armourDamage` | The armour it took; 0 when it had none. | |
| `armour` | The armour left; 0 when the hit kills. | |
| `bone` | The game's tag of the bone hit; 0 unknown. | The killing blow's bone tag; 0 unknown. |
| `part` | The body part of that bone, or nil. | The killing blow's body part, or nil. |

A player who hit or killed the ped and has left the server since is still named: `attacker` or
`killer` is then a player who left, as [`Player.OnLeft`](ref:hook/Player.OnLeft) hands over. Its
properties (`Id`, `Name`, `Account`) still read; its methods find nothing.

`bone` is the game's tag for the bone the hit landed on: a hash of the bone's name in the ped's
skeleton. `part` is the body part of that bone: `'head'`, `'neck'`, `'torso'`, `'pelvis'`,
`'leftArm'`, `'rightArm'`, `'leftHand'`, `'rightHand'`, `'leftLeg'`, `'rightLeg'`, `'leftFoot'` or
`'rightFoot'`, or nil when the bone is unknown. The game that reports the hit sends the tag alone;
the server names the part from it with its own table of the skeleton's bones ([Fights and
damage](fights.md) lists which bones make each part). A ped that died in its own game (a fall, a
fight between peds) or was set to 0 health has `bone` 0 and `part` nil.

```lua
Ped.OnDied(function(ped, death)
    if death.killer and death.part == 'head' then
        print(ped, 'was killed by a headshot from', death.killer)
    end
end)
```

## Objects

An [`Object`](ref:class/Object) is a prop every game shows in the same place. A physical object
is simulated by a game near it; a frozen one by nobody, and it stays exactly where the server put
it.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`Object.Create(model, position)`](ref:function/Object.Create) | `Object` | A new object, exactly there. Raises at the entity limit, or when the place is off the map. |
| [`Object.Get(id)`](ref:function/Object.Get) | `Object?` | The object with this id: a `Pickup` for a pickup. |
| [`Object.All()`](ref:function/Object.All) | `Object[]` | Every shared object, pickups among them, by id. |
| [`object:IsFrozen()`](ref:method/Object:IsFrozen), [`object:SetFrozen(on)`](ref:method/Object:SetFrozen) | `boolean`; `boolean, reason?` | Whether it is held in place; holds it, or lets physics have it. |

```lua
Command.Register('barrier', function(player)
    if not player then return end
    local barrier = Object.Create('prop_am_barrier_rope_01c', Vector3(-995.0, -2695.0, 20.0))
    barrier:SetFrozen(true)
end)
```

An object faces its heading when it is made. To lay it flat or on its side, turn it whole with
[`object:SetRotation(rotation)`](ref:method/Entity:SetRotation) right after `Object.Create`: it
appears turned so in every game, a game that comes later included.
[`object:GetRotation()`](ref:method/Entity:GetRotation) reads it back as pitch (`x`), roll (`y`)
and heading (`z`), in degrees from -180 to 180.

```lua
Command.Register('fallen', function(player)
    if not player then return end
    local barrier = Object.Create('prop_am_barrier_rope_01c', Vector3(-995.0, -2695.0, 20.0))
    barrier:SetFrozen(true)
    barrier:SetRotation(Vector3(90.0, 0.0, 0.0))
end)
```

A ped stands upright: `SetRotation` on a ped stores its pitch and roll, and `GetRotation` reads
them back, but every game shows its heading only.

The map's own objects (a display case, a till) are not `Object`s: what players break or loot of
them is shared on its own, see [Broken and looted map objects](map-objects.md).

### Without collision

[`object:SetCollision(false)`](ref:method/Object:SetCollision) lets everything pass through an object
in every game: a preview, a decoration. Freeze it too, or it falls through the ground.
[`object:HasCollision()`](ref:method/Object:HasCollision) reads it.

### A prop in a hand, a car on a truck

[`object:AttachTo(target, options?)`](ref:method/Object:AttachTo) and
[`vehicle:AttachTo(target, options?)`](ref:method/Vehicle:AttachTo) fasten an object or a vehicle to a
player, a ped, a vehicle or an object, with the options of
[`player:AttachTo`](players.md#attaching-a-player): `bone`, `offset`, `rotation`, `collision`.

| Method | Returns |
| --- | --- |
| [`object:AttachTo(target, options?)`](ref:method/Object:AttachTo), [`vehicle:AttachTo(...)`](ref:method/Vehicle:AttachTo) | `true`, or `false` and a reason: those of `player:AttachTo`, and `invalid` for a pickup and a door. |
| [`object:Detach()`](ref:method/Object:Detach), [`vehicle:Detach()`](ref:method/Vehicle:Detach) | Lets it go where the target has it; false when it was fastened to nothing. |
| [`object:GetAttachedTo()`](ref:method/Object:GetAttachedTo), [`vehicle:GetAttachedTo()`](ref:method/Vehicle:GetAttachedTo) | What it is fastened to and how, or nil. |
| [`player:GetAttachedEntities()`](ref:method/Player:GetAttachedEntities), [`entity:GetAttachedEntities()`](ref:method/Entity:GetAttachedEntities) | The objects and vehicles fastened to it. |
| [`Entity.OnDetached(fn)`](ref:hook/Entity.OnDetached) | `fn(entity, target, reason)` when one is let go. |

```lua
-- The hand's bone and where in it the prop sits: try them in the game.
local HAND, IN_HAND = 'PH_R_Hand', Vector3(0.0, 0.0, 0.0)

local function hold(player, model)
    local prop = Object.Create(model, player:GetPosition())
    local ok, why = prop:AttachTo(player, { bone = HAND, offset = IN_HAND })
    if not ok then
        prop:Delete()
        return nil, why
    end
    return prop
end

-- What a player held goes with them; anything else let go stays where it fell.
Entity.OnDetached(function(entity, target, reason)
    if entity.Kind == 'object' and reason == 'target-gone' then entity:Delete() end
end)
```

- **Every game fastens its own copy** to its own copy of the target, a game that joins later too. No
  game simulates it meanwhile and none of its motion is sent, so many props cost little.
- **It is shown exactly where its target is shown**: a prop in the hand of a player behind a wall, or of
  a hidden one, is not sent either.
- **Let go**, it stands where the target had it (the offset from the target's own place, not from the
  bone) and the nearest game takes it over: a prop falls, a car rolls. A frozen object stays in the air.
- **It is let go** by `Detach`, by `entity:SetPosition` (`'moved'`), when the target is deleted or
  leaves (`'target-gone'`), dies (`'target-died'`), or when the two are no longer in one routing bucket
  (`'bucket'`).
- **People in a fastened vehicle stay in it**, and whoever sits at its wheel drives nothing.
- A towed car hangs stiffly at the offset: it does not swing or roll on its wheels.
- The bones of a model by name: [Bones and sizes](#bones-and-sizes).
- **The rotation is in degrees**, as everywhere in ROME VI. A script that runs the native
  `ATTACH_ENTITY_TO_ENTITY` itself gives it radians ([Natives](natives.md)).
- **Not tried in the game yet**: how a towed car looks on a slope.

## Pickups

A [`Pickup`](ref:class/Pickup) is an object a player takes by walking into it. What it gives is
the resource's to decide.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`Pickup.Create(model, position, respawnMs?)`](ref:function/Pickup.Create) | `Pickup` | A new pickup. After it is taken it is hidden and comes back after `respawnMs` milliseconds (at most a day); without one, or with 0, it leaves the world once taken. |
| [`Pickup.Get(id)`](ref:function/Pickup.Get) | `Pickup?` | The pickup with this id. |
| [`Pickup.All()`](ref:function/Pickup.All) | `Pickup[]` | Every pickup, by id. |
| [`pickup:IsAvailable()`](ref:method/Pickup:IsAvailable) | `boolean` | Whether it is there to take now. |

The player's game claims a pickup. The server checks that the player is in the world, alive and
within 3 m of it, asks the resources ([`Pickup.OnPickingUp`](ref:hook/Pickup.OnPickingUp)), and
the first player accepted has it. It is hidden for everyone until it comes back.

| Hook | Handler | When |
| --- | --- | --- |
| [`Pickup.OnPickingUp(fn)`](ref:hook/Pickup.OnPickingUp) | `fn(pickup, player)` | **Asks.** A player in the world, alive and within 3 m, claims it. Return `false` to refuse: the pickup stays. |
| [`Pickup.OnCollected(fn)`](ref:hook/Pickup.OnCollected) | `fn(pickup, player)` | The player has it: give them what it is for. |
| [`Pickup.OnRespawned(fn)`](ref:hook/Pickup.OnRespawned) | `fn(pickup)` | It is back. |

```lua
local medkit = Pickup.Create('prop_am_com_bag_firstaid_01a', Vector3(-982.0, -2705.0, 20.0), 30000)

Pickup.OnCollected(function(pickup, player)
    if pickup == medkit then
        player:SetHealth(200)
    end
end)
```

A hook that asks is answered by what its handlers return before they first wait: one `false` is
enough to refuse, every handler still runs, and a handler that waits first has allowed.

```lua
Pickup.OnPickingUp(function(pickup, player)
    if player:GetTeam() == 'guards' then
        return false
    end
end)
```

## Doors

A [`Door`](ref:class/Door) is a door of the map that the server keeps locked or unlocked, and can
hold open or shut, for everyone: a house's front door as well as a garage door, a gate or a vault. The game has no door system of its own: each game finds the door by its model and
place, and applies the lock. Opening an unlocked door is each game's own, unless the server holds it.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`Door.Add(name, model, position)`](ref:function/Door.Add) | `Door` | Puts the map's door of this model near this place under the server's lock, unlocked. Adding a name again moves that door, and unlocks it. Raises when the place is off the map or the model is not one. |
| [`Door.Get(name)`](ref:function/Door.Get) | `Door?` | This resource's door of that name. |
| [`Door.All()`](ref:function/Door.All) | `Door[]` | This resource's doors, by name. |
| [`door.Name`](ref:property/Door.Name) | `string` | Its name, 1 to 64 bytes. |
| [`door:IsLocked()`](ref:method/Door:IsLocked), [`door:SetLocked(locked)`](ref:method/Door:SetLocked) | `boolean`; `boolean, reason?` | Whether it is locked; locks or unlocks it, and every game near it applies that. |
| [`door:SetOpen(open, options?)`](ref:method/Door:SetOpen) | `boolean, reason?` | Opens or shuts it and holds it there, in every game: `true`, `false`, or a share from 0 to 1. `seconds` in the options says how long it takes. Without `open` it is not held any more. |
| [`door:GetOpen()`](ref:method/Door:GetOpen) | `number?` | How far open it is held, or on its way to be; `nil` when it is not held. |
| [`door:Remove()`](ref:method/Door:Remove) | `boolean` | Gives the door back to the game. |

A resource names its doors, and the names are its own: two resources can each have a door called
`'gate'`, and they are two doors. A resource's doors go back to the game when it stops.

```lua
local gate = Door.Add('gate', 'prop_am_gate_compound_02b_l', Vector3(-975.0, -2690.0, 20.0))
gate:SetLocked(true)
print(gate.Name, 'is locked:', gate:IsLocked())
```

```lua
Command.Register('opengate', function(player)
    if not player then return end
    local gate = Door.Get('gate')
    if gate then
        gate:SetLocked(false)
    end
end)
```

### Garage doors, gates and vaults

A door only a script opens stays locked, and [`door:SetOpen`](ref:method/Door:SetOpen) moves it:

```lua
local gate = Door.Add('gate', 'prop_am_gate_compound_02b_l', Vector3(-975.0, -2690.0, 20.0))
gate:SetLocked(true)

Command.Register('gate', function(player)
    if not player then return end
    gate:SetOpen((gate:GetOpen() or 0) == 0, { seconds = 4 })
end)
```

- **The lock is for players.** `SetOpen` opens a locked door too, and the lock counts again once the
  door is shut. Until then anyone can walk through.
- **With `seconds`** (up to 60) every game moves the door evenly over that time, so it is at the same
  place for everyone, also for a player who comes while it moves. **Without**, the game moves it with its
  own speed and sound, which can differ a little between games.
- **It stays there.** The game does not shut a held door behind people, and who comes near an hour later
  finds it open. `gate:SetOpen()` lets go: it shuts, and opening it is each game's own again.
- **A share** such as `0.3` opens it that far. Below 0 a hinged door opens the other way.
- **What stands in the way** of a door that moves is each game's own physics: keep a car out of a gate
  before you shut it.

Holding doors open is read in the game's code and **not tried in the game yet**.

## What they share with vehicles

Peds, objects and pickups are entities, so the `Entity` functions, properties, methods and hooks
of [Vehicles](vehicles.md) work on them: [`Entity.Get`](ref:function/Entity.Get),
[`Entity.All`](ref:function/Entity.All), `Id`, `Kind` (`'ped'`, `'object'` or `'pickup'`),
`Model`, [`GetPosition`](ref:method/Entity:GetPosition) and the other place methods,
[`GetCreator`](ref:method/Entity:GetCreator), [`GetSimulator`](ref:method/Entity:GetSimulator),
[`SetLifetime`](ref:method/Entity:SetLifetime), [`Delete`](ref:method/Entity:Delete),
[`Exists`](ref:method/Entity:Exists), [`Entity.OnCreated`](ref:hook/Entity.OnCreated),
[`Entity.OnRemoved`](ref:hook/Entity.OnRemoved) and
[`Entity.OnSimulatorChanged`](ref:hook/Entity.OnSimulatorChanged). Doors are not entities:
`Entity.All` and the entity hooks leave them out.

Every resource can also keep named values on a ped, an object or a pickup, such as the shop a ped
works in or the loot in a crate, with [`entity:SetData`](ref:method/Entity:SetData): see
[Entity data](entity-data.md).

## Bones and sizes

A model has named points, its **bones**: a car's `boot`, `bonnet`, `engine`, `fuel_cap` or
`door_dside_f`, a person's `SKEL_Head` or `PH_R_Hand`. With them a script knows where a trunk is, where
to stand at a door, or where a thing in a hand goes, on every model and without numbers of its own.

| Call | Returns |
| --- | --- |
| [`entity:GetBonePosition(bone, offset?)`](ref:method/Entity:GetBonePosition) | Where the bone is in the world and how it is turned, at once, by the place the server has the entity at. |
| [`entity:GetSize()`](ref:method/Entity:GetSize) | Its box: the lowest and the highest corner, in its own frame. |
| [`entity:GetBones()`](ref:method/Entity:GetBones) | The names of its bones. |
| [`Model.GetBone(model, bone)`](ref:function/Model.GetBone), [`Model.GetSize(model)`](ref:function/Model.GetSize), [`Model.GetBones(model)`](ref:function/Model.GetBones) | The same of a model, without an entity. |
| [`Model.Learn(model)`](ref:function/Model.Learn) | A promise: true once the server knows the model. |
| [`entity:AskBone(bone)`](ref:method/Entity:AskBone), [`player:AskBone(bone)`](ref:method/Player:AskBone) | A promise of where the bone is **now**, from the game that moves the entity. |

```lua
local REACH = 1.5   -- metres

-- Whether a player stands at a car's trunk.
local function atTrunk(player, car)
    local at = car:GetBonePosition('boot') or car:GetBonePosition('bumper_r')
    return at ~= nil and at:Distance(player:GetPosition()) < REACH
end
```

- **The server learns a model once.** It has no game files, so the first question about a model goes to
  one player's game, a second game confirms it, and the answer is kept until the server stops. Until
  then everything but `Model.Learn` answers nil. Ask early (`Model.IsKnown(model)` when your resource
  starts), or wait with `Model.Learn(model):Await()`.
- **`GetBonePosition` is where the bone rests:** the place of a shut door, a person who stands still. For
  a door that is open or a hand in an animation, ask with `AskBone`; its answer is a player's game's
  word, so don't decide with it who gets something.
- **Names differ between models.** A bus has no `boot`; print `entity:GetBones()` to see what there is.
  A name's case does not matter.
- For a prop in a hand give the name to `AttachTo`: `{ bone = 'PH_R_Hand' }` is the point the game's own
  props use, `SKEL_R_Hand` the wrist.

The names and the places were read from the game's own data. That a game answers as described is **not
tried in the game yet**.

## Limits

A resource has at most [`resource_entity_limit`](ref:setting/resource_entity_limit) entities
(vehicles, peds and objects; 1024 unless the owner changes it) and
[`resource_ped_limit`](ref:setting/resource_ped_limit) peds (128) at once. The server holds at
most 4096 in all. When a resource stops, everything it made leaves the world, except what it set
to `entity:SetLifetime('forever')`.

The server package's example resource `compound` puts this page together: guards on patrol who
hate players, a gate locked until the last guard falls, and pickups nobody can take while a guard
stands.
