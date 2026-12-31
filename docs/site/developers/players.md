---
title: Players
description: The Player class in full. Finding players, joining, spawning, health, armour and weapons, attribute ranks, money, teams, vehicles, permissions and leaving.
description: The Player class in full. Finding players, joining, spawning, health, armour and weapons, money, teams, spectating, vehicles, permissions and leaving.
audience: developers
order: 16
section: The shared world
---

# Players

A [`Player`](ref:class/Player) is a player connected to the server. This page follows a player
from joining to leaving and lists everything a server script can ask of them or do to them.

There is one object per player. [`Player.Get(3)`](ref:function/Player.Get) returns the same object
every time, so players compare with `==` and work as table keys (`money[player] = 500`). A
player keeps their id for as long as they are on the server, also when their game reconnects. A
player who leaves and joins again is a new object with a new id.

A game that loses its connection keeps trying to get back on for 60 seconds, and the server keeps
the player's seat as long: back in time, they are the same player. When the seat is gone sooner
(the server restarted, or the player's launcher lost the server too, which frees the seat at
once), the game joins again by itself: the old player leaves as `'disconnected'` and a new one
joins, with the same account.

## Finding players

| Function | Returns |
| --- | --- |
| [`Player.Get(id)`](ref:function/Player.Get) | The player with this id, or nil. |
| [`Player.GetByAccount(account)`](ref:function/Player.GetByAccount) | The connected player of this portal account, or nil. It takes the account with or without `account:`. |
| [`Player.All()`](ref:function/Player.All) | Every player on the server, by id. |
| [`Player.Count()`](ref:function/Player.Count) | How many players are on the server. |

```lua
Command.Register('who', function()
    print(Player.Count(), 'players')
    for _, player in ipairs(Player.All()) do
        print(player.Id, player.Name)
    end
end)
```

## Who a player is

| Property | Type | Meaning |
| --- | --- | --- |
| [`player.Id`](ref:property/Player.Id) | `integer` | The server's id for this player. Small, and never given to anyone else while the server runs. |
| [`player.Name`](ref:property/Player.Name) | `string` | Their name. |
| [`player.Account`](ref:property/Player.Account) | `string?` | Their portal account (`account:3f2a-77`): the same id on every server and across name changes. What a server keeps under it (money, skins, saved data) is that server's own. |
| [`player.Native`](ref:property/Player.Native) | natives | The game's natives, run in this player's game: see [Natives](natives.md). |

Properties are read once, when the object is made, and cannot be assigned.

A player's id lasts one visit. **Keep a player's data under `player.Account`**: it is the same
when they come back, on any server, and after a name change. It is nil only for a player who
joined without signing in, which a server that requires the portal does not allow.

```lua
Player.OnSpawned(function(player)
    if not player.Account then return end
    local visits = (Storage.Get(player.Account) or 0) + 1
    Storage.Set(player.Account, visits)
    print(player.Name, 'has been here', visits, 'times')
end)
```

[Storage](storage.md) keeps small values like this across restarts.

## Joining

1. The player picks your server in the launcher and presses Join. The launcher signs them in and
   starts the game.
2. Their game asks to join. When a resource listens to
   [`Player.OnConnecting`](ref:hook/Player.OnConnecting), it decides first: it can refuse them,
   or hold them (a check, a queue) with its own words over the loading screen. A held player
   has no player id and takes no slot yet. [Letting players in](joining.md) explains it.
3. The game's loading screen stays up. Half a second after the game has its world up (it asks to
   take the loading screen down), ROME VI asks the game's missions to leave, the way the game
   itself does, so its opening cutscene never plays, and ends any that are still there 10
   seconds later. From then on the
   game may start no mission or other script of its story: **the game's own story never runs on
   a server.** The story's main script stays, because it runs the pause menu and the map, so both
   open as usual. Only then does the game tell the server it has reached free roam.
4. Resources hear [`Player.OnJoining`](ref:hook/Player.OnJoining): the player's game reached the
   server's world.
5. The player is **hidden** from everyone until a resource spawns them.
6. The player's game keeps its loading screen up until they stand at that spawn as their skin,
   with the ground around them loaded (up to a minute on a slow PC), and shows no page until
   then. A resource that holds the spawn ([`player:SetSpawnHold`](ref:method/Player:SetSpawnHold))
   gets the loading screen taken down for its own screen instead, as soon as a page of it has the focus or a camera
   of it shows (15 seconds later at the latest).

A player who comes from another server without a restart sees the camera pull out into the sky, the game's
loading screen, and the camera come down at the spawn. One who comes from single player sees a cover that
hides their story at once, then the same loading screen and the same way down. Until your server places
them they are nowhere for it: `player:GetPosition()` gives no place of the world they came from.
Your resources can take over the loading screen and the camera:
[The loading screen and the sky camera](join-camera.md).

A game that has not reached free roam within 5 minutes of joining is removed and its slot freed.
The player is told `Your game did not leave the story for free roam. Restart it from the launcher.`

`Player.OnJoining` is heard again when a player's game reconnects. It is **not** heard for the
players already on the server when a resource starts (or restarts): a resource's scripts see them
from their first line, so loop [`Player.All()`](ref:function/Player.All) at the top level.

```lua
local function spawn(player)
    if not player:IsSpawned() then
        player:Spawn(Vector4(-990.0, -2700.0, 20.0, 90.0))
    end
end

Player.OnJoining(spawn)

for _, player in ipairs(Player.All()) do
    spawn(player)
end
```

## Spawning

[`player:Spawn(position, heading?)`](ref:method/Player:Spawn) orders the player's game to put them
in the world there. The heading is in **degrees**, the game's own heading, 0 when left out. A
[`Vector4`](ref:class/Vector4) gives both: its `w` is the heading.

```lua
local spawns = {
    Vector4(-1000.0, -2710.0, 20.0, 0.0),
    Vector4(-980.0, -2690.0, 20.0, 180.0),
}

Player.OnJoining(function(player)
    player:Spawn(spawns[math.random(#spawns)])
end)

Player.OnSpawned(function(player)
    print(player.Name, 'is in the world')
end)
```

- `player:Spawn` returns `true` once the spawn is ordered, `false` when the player has left.
- You can spawn a player at any time after `Player.OnJoining`, also after waiting for a database
  or the web. A spawn ordered before their game reached free roam waits: the server sends it once
  the game is there. The console shows `spawn ordered at x, y, z · sent once in free roam`, then
  `spawned at x, y, z` when the game confirms. A later spawn replaces one that waits.
- **The first spawn after joining is confirmed when the player sees the world**: their game holds
  them at the spawn until the ground around them is loaded, then takes its loading screen down
  and confirms. So `Player.OnSpawned` and whatever your resource does then (a notice, a weapon)
  happen in view. A first spawn after a held spawn comes
  in view the same way: the camera goes up over the sky and down at the spawn.
- **A later spawn (a respawn) 150 metres or more from where the player is** arrives like that too:
  the screen is black until the ground there is loaded, 5 seconds at most. Until then the other
  players don't see them and cannot hit them. A nearer one is placed and confirmed at once.
- The game confirms the spawn with the spawn's one-time token. Only then is the player shown to
  everyone, and resources hear [`Player.OnSpawned`](ref:hook/Player.OnSpawned). A wrong, old or
  reused token is refused.
- A spawn brings a dead player back, with full health. The server spawns a dead
  player by itself after a while, unless your resource does it first or turns that off (see
  [Fights and damage](fights.md#respawning-after-a-death)).
- [`player:IsSpawned()`](ref:method/Player:IsSpawned) is true from the game's confirmation until
  the player is taken out. It is false after `player:Despawn()`, while a new spawn is on its way,
  and after their game reconnects. A dead player is still spawned.
- [`player:GetSpawnState()`](ref:method/Player:GetSpawnState) says how far their spawn is, whichever
  resource takes care of it: `'none'` (nobody ordered one), `'held'` (a resource holds it), `'ordered'`
  (on its way) or `'spawned'`. A resource that spawns players only when no other one does asks it, as
  the resource `spawnmanager` of every new server
  ([its rule](../owners/resources.md#the-resource-that-spawns-players)).
- [`player:Despawn()`](ref:method/Player:Despawn) takes them out of the world. They stay
  connected, hidden.
- A player whose game reconnects needs a new spawn. When it is ordered within 30 seconds of their
  return, the server puts them **where they were** instead of at the place you give, if they were
  alive in the world. Every later spawn goes where you say.
- **The first spawn after a reconnect never leaves them in mid-air**: with nothing within 4 metres
  below, their game sets them down on the floor, roof, ground or water under the place before they are
  shown. They are on foot: seat them again with `player:PutInVehicle` if you want that.
- A spawn waits while a resource holds the player
  ([`player:SetSpawnHold`](ref:method/Player:SetSpawnHold)), for a screen before they enter the
  world, and while the player's kept look is made (up to 20 seconds). See
  [Characters](characters.md#a-screen-before-the-spawn).

## Position

| Method | Returns |
| --- | --- |
| [`player:GetPosition()`](ref:method/Player:GetPosition) | Where they are, a [`Vector3`](ref:class/Vector3); nil before their game reported, and once they left. |
| [`player:SetPosition(position)`](ref:method/Player:SetPosition) | Moves them: their game is ordered to. `true`, or `false` and [`'not-spawned'`](ref:reason/not-spawned) or [`'gone'`](ref:reason/gone). |
| [`player:GetHeading()`](ref:method/Player:GetHeading) | Which way they face, in degrees (at least 0, less than 360); nil before their game reported, and once they left. |
| [`player:GetVelocity()`](ref:method/Player:GetVelocity) | How they move, a [`Vector3`](ref:class/Vector3) in metres per second: their vehicle's while they ride one. Nil as for the heading. |
| [`player:GetSpeed()`](ref:method/Player:GetSpeed) | How fast they move, in metres per second: the length of their velocity. Nil as for the heading. |

```lua
Command.Register('bring', function(admin, args)
    if not admin then return end
    local here = admin:GetPosition()
    if here then
        args[1]:SetPosition(Vector3(here.x + 1.0, here.y, here.z))
    end
end, { restricted = true, params = { { name = 'target', type = 'player' } } })
```

A player only moves far when the server allows it: the server checks each player's movement
against their last place and refuses impossible jumps that it did not order. The heading and the
velocity come from the same place the position does: what their game last reported and the server
accepted. Reading them sends nothing.

## Health

| Method | Returns |
| --- | --- |
| [`player:GetHealth()`](ref:method/Player:GetHealth) | Their health, in the game's units, as the server keeps it; nil before their game reported, and once they left. |
| [`player:SetHealth(health)`](ref:method/Player:SetHealth) | Sets it, at most their maximum. `0` kills them, nobody's kill: [`Player.OnDied`](ref:hook/Player.OnDied) follows with no killer. |
| [`player:IsDead()`](ref:method/Player:IsDead) | Whether they are dead; false before their game reported. |

`player:SetHealth` returns `true`, or `false` and a reason: [`'not-spawned'`](ref:reason/not-spawned)
before their game confirmed a spawn, [`'dead'`](ref:reason/dead) for a dead player (spawn them
instead), [`'gone'`](ref:reason/gone) once they left.

```lua
Command.Register('heal', function(player)
    if not player then return end
    local ok, reason = player:SetHealth(200)
    if not ok then
        print('Could not heal', player.Name, reason)
    end
end)
```

The server keeps each player's health. It takes a game's own report only downward, and lets it
rise by at most 5 points a second, so a game cannot heal itself at once. How hits lower it is on
[Fights and damage](fights.md).

## Armour and the weapon

The server keeps each player's armour and **one weapon**, as a ped has. Both are ordered to the
player's game at once, and again after every spawn the game confirms. The armour is the server's
as the health is: every hit the server deals takes the armour first, until it is empty, and the
rest comes off the health (see [Fights and damage](fights.md#armour)).

| Method | Returns |
| --- | --- |
| [`player:SetArmour(armour)`](ref:method/Player:SetArmour) | Sets their armour, 0 to 100, rounded to a whole number. `true`, or `false` and [`'dead'`](ref:reason/dead) or [`'gone'`](ref:reason/gone). |
| [`player:GetArmour()`](ref:method/Player:GetArmour) | Their armour as the server keeps it: 0 until a resource sets it, lowered by every hit that reaches it. |
| [`player:GiveWeapon(weapon, options?)`](ref:method/Player:GiveWeapon) | Puts this weapon in their hands, by its `WEAPONSPEC_` name or its 32-bit hash, or a weapon of your own ([`Weapon.Define`](ref:function/Weapon.Define), see [Fights](fights.md#your-own-weapons)). `options.attachments` is a list of attachments to put on it (see below). Another call replaces both. `true`, or `false` and [`'dead'`](ref:reason/dead) or [`'gone'`](ref:reason/gone). |
| [`player:GetWeapon()`](ref:method/Player:GetWeapon) | The 32-bit hash of the weapon the server gave (the `Weapon` when it is one of your own), or nil. |
| [`player:RemoveWeapon(weapon?)`](ref:method/Player:RemoveWeapon) | Takes the weapon the server gave, or the one named, out of their hands and their inventory. |
| [`player:SetWeaponAttachments(attachments)`](ref:method/Player:SetWeaponAttachments) | Replaces the attachments on the weapon the server gave; `{}` takes them all off. `true`, or `false` and [`'unarmed'`](ref:reason/unarmed) when the server gave no weapon, or [`'gone'`](ref:reason/gone). |
| [`player:GetWeaponAttachments()`](ref:method/Player:GetWeaponAttachments) | The 32-bit hashes of the attachments on it, in the order given; `{}` when none. |

- **A death takes the armour**: it is 0 afterwards until a resource sets it again.
- The weapon stays through deaths and spawns, until `player:RemoveWeapon()` or the player leaves.
- `player:RemoveWeapon()` takes the weapon out of the player's hands and their inventory, the weapon
  wheel included, within a moment, and it is no longer given at a spawn. Name a weapon to take that
  one instead: one the player picked up, or one given before (`GiveWeapon` with another weapon
  leaves the old one in the wheel). The ammunition is not touched. Not checked in the game yet.

```lua
Player.OnJoining(function(player)
    player:GiveWeapon('WEAPONSPEC_PISTOL_SERVICE_DEFAULT', {
        attachments = { 'weaponmod_pistol_service_muzzle_suppressor_01' },
    })
end)

Player.OnSpawned(function(player)
    -- A death takes the armour, so give it at every spawn.
    player:SetArmour(100)
end)
```

### Weapon attachments

Attachments are what the game puts on a weapon: **parts** (`weaponmod_` names: sights, muzzles,
magazines, stocks), **decorations** (`weapondeco_`: tints, finishes, patterns) and **kits**
(`weaponkit_`, a set of them). The [weapon attachments](/catalog/weapon_attachments) list of the
game catalog has every one, with the weapon specs that take it; a weapon spec's page lists the
attachments it takes, by slot.

- Give them by name or by 32-bit hash, at most 40, each once. A list that breaks these rules
  raises an error and changes nothing.
- The server keeps them with the weapon and tells the player's own game and every game that
  shows the player (a game is told them when the player comes into its view): each puts them on
  that player's weapon in hand, and puts one back when the game dropped it (a weapon drawn
  again, a respawn) within half a second.
- An attachment the weapon does not take (a part of another weapon) is skipped: each game tries
  it five times and gives it up. What the game does with two parts of one slot is not checked in
  the game yet: give one a slot.
- Only the server's weapon has them: a weapon the player picked up has none, and the list is
  forgotten with the weapon (`RemoveWeapon`, a new `GiveWeapon`, the player leaving).
- Not yet checked in the game: whether a decoration's tint and a kit's parts show the same way as
  a part.

```lua
Command.Register('scope', function(player)
    if not player then return end
    local attachments = player:GetWeaponAttachments()
    attachments[#attachments + 1] = 'weaponmod_pistol_service_sight_mdot_01'
    local ok, why = player:SetWeaponAttachments(attachments)
    if not ok then print('no scope:', why) end
end)
```

## Attribute ranks

A character has **attributes**, the stats the game keeps for it (its most health, stamina and
the like), each with a **rank** from 0 to 100. A resource can set them, and the server keeps
them: each server has its own ranks for a player, saved under their portal account in that
server's world file, so a player can be strong on one server and weak on another.

| Method | Returns |
| --- | --- |
| [`player:SetAttributeRank(attribute, rank)`](ref:method/Player:SetAttributeRank) | Sets one rank: `attribute` is the game's number for the stat, 0 to 40, and `rank` 0 to 100, both whole numbers (anything else raises). `true`, or `false` and [`'gone'`](ref:reason/gone). |
| [`player:GetAttributeRank(attribute)`](ref:method/Player:GetAttributeRank) | The rank this server keeps for it, or nil when it keeps none (the character has the game's own). |
| [`player:ClearAttributeRank(attribute)`](ref:method/Player:ClearAttributeRank) | Forgets the kept rank, and their game gives the attribute back its own rank. |

- Their game is told at once, and again when they join, after each spawn and after a skin is
  made. It puts the ranks on their character and tries again, for up to 10 seconds, until the
  game reads them back.
- Attributes no resource set keep the game's own ranks: a player this server keeps nothing for
  plays with the game's.
- When they leave the server, their game gives each attribute back the rank it had before, so
  the ranks of one server never follow them to another.
- A player without a portal account (a development server's bot) has their ranks for this
  visit only.
- **Not yet checked in the game:** which number is which stat. The game's character data
  suggests 30 is the most health, 31 the most stamina and 33 the most focus. What a rank changes
  in play, and whether the game's own scripts set one back, are not checked either.

```lua
-- 31 looks like the most stamina in the game's data; not yet checked in the game.
local STAMINA = 31

Command.Register('trained', function(player)
    if not player then return end
    local rank = player:GetAttributeRank(STAMINA)
    player:SetAttributeRank(STAMINA, rank and math.min(rank + 10, 100) or 60)
end)
```

## Animations

[`player:PlayAnimation(dictionary, clip, options?)`](ref:method/Player:PlayAnimation) plays one of
the game's clips on the player's ped. Their own game plays it and every other game shows it on
their ped, a game whose player enters the world later too.

```lua
Command.Register('sit', function(player)
    if not player then return end
    player:PlayAnimation('your@dictionary', 'your_clip', { loop = true })
end)

Command.Register('stand', function(player)
    if player then player:StopAnimation() end
end)
```

| Option | What it does |
| --- | --- |
| `loop` | Repeat until stopped. |
| `duration` | Stop after this many milliseconds (1 to 3600000); the clip's own length if left out. |
| `rate` | How fast: -10 to 10 times the clip's own speed, not 0. |
| `startPhase` | Where in the clip it starts, 0 to 1. |
| `flags`, `aiFlags`, `ikFlags` | The game's own animation flags, animation task flags and IK flags, passed as they are. `aiFlags = 1` plays the clip beside what the player does, so the legs keep moving; `ikFlags = 0x8000` is the game's upper-body flag. |
| `blendInDuration`, `blendOutDuration` | How long the clip takes to blend in, and to blend out when it ends: 0 to 10000 milliseconds, 125 each if left out (what the game's own scripts use most). 0 starts or ends it at once. |

- One animation a player: another call replaces it. It ends with
  [`player:StopAnimation()`](ref:method/Player:StopAnimation), when its `duration` passed, when the
  resource that played it stops, and when the player dies, spawns again or leaves.
- [`player:IsPlayingAnimation(dictionary?, clip?)`](ref:method/Player:IsPlayingAnimation) and
  [`player:GetAnimation()`](ref:method/Player:GetAnimation) say what plays.
- A dictionary streamed by a resource (a `.zcd` file in `stream/`, see
  [Custom assets](custom-assets.md)) is named by its file's name without `.zcd`.
- A game that starts showing an animation late starts it from `startPhase`, not where the
  player's own game is in it.
- Dictionary and clip names are 1 to 128 characters: the game's longest dictionary name is 120.
- Peds have their own: [`ped:PlayAnimation`](ref:method/Ped:PlayAnimation).
- [Emotes and item animations](emotes-and-item-animations.md) lists ready clips of the game's:
  gestures, poses to hold, and healing, armour and adrenaline clips.

## Money

The server keeps each player's **cash** and **bank** balance, per portal account, across
visits and restarts: whole dollars from 0 to 2,147,483,647 each. A change past that is refused
with [`'limit'`](ref:reason/limit) and nothing changes; taking more than they have is refused
with [`'not-enough'`](ref:reason/not-enough) and nothing is taken.

| Method | Returns |
| --- | --- |
| [`player:GetCash()`](ref:method/Player:GetCash), [`player:GetBank()`](ref:method/Player:GetBank) | The balance. |
| [`player:SetCash(amount)`](ref:method/Player:SetCash), [`player:AddCash(amount)`](ref:method/Player:AddCash), [`player:RemoveCash(amount)`](ref:method/Player:RemoveCash) | `true`, or `false` and a reason. |
| [`player:SetBank(amount)`](ref:method/Player:SetBank), [`player:AddBank(amount)`](ref:method/Player:AddBank), [`player:RemoveBank(amount)`](ref:method/Player:RemoveBank) | The same, for the bank. |
| [`player:Deposit(amount)`](ref:method/Player:Deposit), [`player:Withdraw(amount)`](ref:method/Player:Withdraw) | Cash to bank and back, both balances in one change. |

```lua
Command.Register('fine', function(player)
    if not player then return end
    local ok, reason = player:RemoveBank(250)
    print(ok and 'Fined $250' or ('No fine: ' .. reason))
end)
```

[`Player.OnMoneyChanged`](ref:hook/Player.OnMoneyChanged) hears every change. Accounts that are
not online, refusing what the game does, and more examples are on [Money](money.md).

## Teams

[`player:SetTeam(team)`](ref:method/Player:SetTeam) puts a player in a team: a name of 1 to 64
bytes, or nil for none. [`player:GetTeam()`](ref:method/Player:GetTeam) reads it, nil when they
have none. Teams are for friendly fire ([`Fight.SetFriendlyFire`](ref:function/Fight.SetFriendlyFire),
on [Fights and damage](fights.md)). The teams a resource set go when it stops.

```lua
Player.OnJoining(function(player)
    player:SetTeam(player.Id % 2 == 0 and 'red' or 'blue')
    print(player.Name, 'plays for', player:GetTeam())
end)
```

## Passing through other players

[`player:SetCollidesWith(other, false)`](ref:method/Player:SetCollidesWith) makes two players
pass through each other, on foot and in their cars; `true` lets go.
[`player:SetCollidesWithPlayers(false)`](ref:method/Player:SetCollidesWithPlayers) makes a player
pass through every other player, those who join later too.
[`player:HasCollisionWith(other)`](ref:method/Player:HasCollisionWith) and
[`player:HasCollisionWithPlayers()`](ref:method/Player:HasCollisionWithPlayers) read it.

- The server keeps it and tells every game, and a game whose player spawns later is told then.
- Each resource holds its own: two players collide again once every resource that made them pass
  let go, stopped, or one of them left. A server holds at most 4,096 pairs.
- The game keeps a short list (20 entries) of what one body passes through. Each game applies it
  to the **nine nearest** players it should pass through, with their cars; players further away
  collide until they come closer.
- Only touching is changed. Bullets and blows still hurt: use [`Fight`](fights.md) rules (teams,
  friendly fire) to stop players hurting each other.

A safe zone where players pass through each other, built from an [area](areas.md):

```lua
local zone = Area.CreateSphere(Vector3(120.0, -1300.0, 29.0), 80.0)

Area.OnEntered(function(area, player)
    if area == zone then player:SetCollidesWithPlayers(false) end
end)

Area.OnLeft(function(area, player)
    if area == zone then player:SetCollidesWithPlayers(true) end
end)
```

To move a player out of sight while the screen is dark, fade it out first in their game: see
[Natives](natives.md#fading-the-screen).

This is built on the server and in the game client, and **not tried in the game yet**.

## Carrying another player

[`player:Carry(other)`](ref:method/Player:Carry) makes a player pick another up and carry them
over the shoulder, with the game's own carry, in every game that sees them: the carrier's, the
carried player's own (they see themselves carried) and everyone near, players who come near
later or join later too. [`player:Drop()`](ref:method/Player:Drop) puts them down; it works on
either player of the carry. [`player:GetCarried()`](ref:method/Player:GetCarried) and
[`player:GetCarrier()`](ref:method/Player:GetCarrier) read it.

The server checks and keeps every carry:

- Both players are in the world and alive, on foot, in the same routing bucket and within 3 m of
  each other, and neither already carries someone or is carried. Otherwise `Carry` returns
  `false` and a reason: [`'gone'`](ref:reason/gone), [`'not-spawned'`](ref:reason/not-spawned),
  [`'dead'`](ref:reason/dead), [`'in-vehicle'`](ref:reason/in-vehicle),
  [`'bucket'`](ref:reason/bucket), [`'too-far'`](ref:reason/too-far) or
  [`'taken'`](ref:reason/taken).
- A carry ends when a resource drops it, the resource that started it stops, either player dies,
  leaves, gets in a vehicle, moves to another routing bucket or is teleported, or the two end up
  more than 10 m apart.
- [`Player.OnCarried`](ref:hook/Player.OnCarried) is heard when one starts and
  [`Player.OnCarryEnded`](ref:hook/Player.OnCarryEnded) when one ends, with why: `'dropped'`,
  `'stopped'`, `'died'`, `'left'`, `'in-vehicle'`, `'bucket'`, `'teleported'` or `'too-far'`.
  Both players come with it, also one who left.

```lua
Command.Register('carry', function(player, args)
    local other = Player.Get(args[1])
    if not other then return end
    local ok, why = player:Carry(other)
    if not ok then print(player.Name, 'cannot carry', other.Name, why) end
end, { params = { { name = 'player', type = 'integer' } } })

Player.OnCarryEnded(function(carrier, carried, reason)
    print(carrier.Name, 'put down', carried.Name, '(' .. reason .. ')')
end)
```

The carry is started by a resource. A carry a player starts with the game's own prompt stays in
their own game for now: the others do not see it.

This is built on the server and in the game client, and **not tried in the game yet**.

## Spectating

[`player:Spectate(target, look?)`](ref:method/Player:Spectate) makes a player a spectator: their
game watches the world from a camera the server places, and their own body stays where it was.
[`player:StopSpectating()`](ref:method/Player:StopSpectating) gives them their camera and body
back, and [`player:IsSpectating()`](ref:method/Player:IsSpectating) reads it.

| `target` | The camera |
| --- | --- |
| A position ([`Vector3`](ref:class/Vector3)) | At that place, looking at `look` (level and to the north without one). |
| Another [`Player`](ref:class/Player) | Behind and above them, pointed at them, wherever they go. |
| A shared vehicle, ped or object | Behind and above it, pointed at it. |

Call `Spectate` again to move the feed: from one racer to the next, or from a place to a
player. Nothing of the spectator's moves with it.

- **Their body** is parked: hidden, frozen and out of harm, out of their vehicle, and shown to
  nobody. [`player:GetPosition()`](ref:method/Player:GetPosition) still reads where it is, and
  `StopSpectating` puts them back there.
- **What their game is sent** follows the camera: the players, vehicles, peds and objects near
  the feed, not near their body, and their game loads the world around the camera.
  [Visibility](visibility.md) judges it from the feed too: a spectator who follows a player is
  sent what that player is sent, seen with that player's eyes and the marks that apply to them
  (`SetShownTo`, `SetSeesAll`), and the player or entity followed is always shown. Following a
  player gives no more than the player has.
- **Nothing is put on their game.** While they spectate, their game simulates no shared vehicle,
  ped or object (what it simulated goes to the next nearest player's game, and so does a ped
  their game let go), fills no street with pedestrians and traffic, and has no car it brings in,
  seat or pickup taken. They neither shoot nor are shot, and explosions and fires neither come
  from their game nor hurt them.
- **One resource holds a spectator**: another one is answered [`'not-yours'`](ref:reason/not-yours)
  until the first lets go or stops. A resource that stops lets its spectators go.
- `Spectate` returns `true`, or `false` and a reason: [`'not-spawned'`](ref:reason/not-spawned),
  [`'gone'`](ref:reason/gone) (they or the player or entity to follow left),
  [`'bucket'`](ref:reason/bucket) (what to follow is in another routing bucket) or
  [`'refused'`](ref:reason/refused) (the player to follow is a spectator). Spectating themselves
  raises.
- A feed whose player left or whose entity went stays where it last was. A player whose game
  reconnects is no spectator any more: spectate them again in
  [`Player.OnSpawned`](ref:hook/Player.OnSpawned).

A dead player watches their killer until they are spawned again:

```lua
Player.OnDied(function(player, death)
    if Player.Is(death.killer) then
        player:Spectate(death.killer)
    end
end)

Player.OnSpawned(function(player)
    player:StopSpectating()
end)
```

The spectator's game keeps its own controls and HUD: hide or disable what you do not want with
[natives](natives.md) in their game. This is built on the server and in the game client, and
**not tried in the game yet**.

## Invincible and frozen

| Method | Returns |
| --- | --- |
| [`player:SetInvincible(on)`](ref:method/Player:SetInvincible) | `true`, or `false` and [`'gone'`](ref:reason/gone). Nothing in the world hurts them while on. |
| [`player:IsInvincible()`](ref:method/Player:IsInvincible) | Whether they are invincible; false once they left. |
| [`player:SetFrozen(on)`](ref:method/Player:SetFrozen) | `true`, or `false` and `'gone'`. Their game holds them where they are while on. |
| [`player:IsFrozen()`](ref:method/Player:IsFrozen) | Whether they are frozen; false once they left. |

- **Invincible:** the server refuses every hit, explosion and fire on them (the shooter's game is
  told the hit was refused, and [`Player.OnDamaged`](ref:hook/Player.OnDamaged) is not asked),
  and their own game takes no damage from falls, drowning or collisions. A game that reports a
  lower health while they are invincible is not believed. Your own
  [`player:SetHealth`](ref:method/Player:SetHealth) still works on them: `0` kills them.
- **Frozen:** their game holds them in place: on foot their person, and while they drive, the
  vehicle too (it is let go when they leave the driver's seat or are let go). The server does not
  check a frozen player's movement: it is their game that holds them.
- **One value per player, shared by every resource.** The last call wins, whichever resource
  made it, and every resource reads the same answer. A resource that stops does not undo it.
- **Kept with the seat:** through respawns, skin changes, bucket changes and a reconnect within
  the 60 seconds; gone when they leave, and not saved for their next visit (keep it with
  [`player:SetData`](ref:method/Player:SetData) if you want that). It may be set before they
  spawn: their game applies it once they are in the world, and again whenever their person is
  made anew.

A safe zone where nobody is hurt, built from an [area](areas.md):

```lua
local zone = Area.CreateSphere(Vector3(120.0, -1300.0, 29.0), 80.0)

Area.OnEntered(function(area, player)
    if area == zone then player:SetInvincible(true) end
end)

Area.OnLeft(function(area, player)
    if area == zone then player:SetInvincible(false) end
end)
```

An admin freeze:

```lua
Command.Register('freeze', function(admin, args)
    local target = Player.Get(args[1])
    if not target then return end
    target:SetFrozen(not target:IsFrozen())
    print(target.Name, target:IsFrozen() and 'is frozen' or 'can move again')
end, { params = { { name = 'id', type = 'integer' } }, restricted = true })
```

For a cutscene, freeze them and make them invincible before it, and undo both after.

This is built on the server and in the game client, and **not tried in the game yet**.

## Handcuffs

| Method | Returns |
| --- | --- |
| [`player:SetCuffed(on)`](ref:method/Player:SetCuffed) | `true`, or `false` and [`'gone'`](ref:reason/gone). Puts them in the game's own handcuffs, or takes your resource's cuffs off. |
| [`player:IsCuffed()`](ref:method/Player:IsCuffed) | Whether any running resource keeps them cuffed; false once they left. |

- **Each resource's own cuffs.** A player is cuffed while any running resource asks for it. When
  a police resource and a jail resource both cuff someone, the police taking theirs off leaves the
  jail's on. A resource that stops, or fails to start, takes its own cuffs off.
- **Kept with the seat:** through a death, a respawn, a new skin, a bucket change and a reconnect
  within the 60 seconds; gone when they leave. Their game puts the cuffs on again at once on a new
  body (a dead player once they are up), and within a moment when the game itself took them off.
  Every other game shows them as their own game does. Asking again what you asked costs nothing.
- **The stance alone.** Cuffed players can still walk, run, get into a vehicle and drive it. Hold
  them with [`player:SetFrozen`](ref:method/Player:SetFrozen), or keep the controls you choose off
  with [`player:DisableControls`](ref:method/Player:DisableControls). A weapon in their hands
  stays, and aiming it breaks the stance: take it first with
  [`player:RemoveWeapon`](ref:method/Player:RemoveWeapon).
- **After an arrest:** with `arrest_release` on, the release after an arrest takes off only the
  cuffs the arrest put on. Cuffs a resource keeps stay on.

The escort below cuffs the suspect before walking them away:

```lua
Command.Register('arrest', function(officer, args)
    local suspect = Player.Get(args[1])
    if not officer or not suspect then return end
    suspect:RemoveWeapon()
    local ok, why = suspect:SetCuffed(true)
    if not ok then print('Could not cuff: ' .. why) return end
    suspect:AttachTo(officer, { offset = Vector3(0.0, 0.5, 0.0) })
end, { params = { { name = 'id', type = 'integer' } }, restricted = true })

Command.Register('release', function(officer, args)
    local suspect = Player.Get(args[1])
    if not suspect then return end
    suspect:Detach()
    suspect:SetCuffed(false)
end, { params = { { name = 'id', type = 'integer' } }, restricted = true })
```

This is built on the server and in the game client, and **not tried in the game yet**.

## Attaching a player

| Method | Returns |
| --- | --- |
| [`player:AttachTo(target, options?)`](ref:method/Player:AttachTo) | `true`, or `false` and a reason. Fastens them to a player, a ped, a vehicle or an object (or its id); every game shows it. |
| [`player:Detach()`](ref:method/Player:Detach) | Lets them go where they are; false when they were fastened to nothing. |
| [`player:GetAttachedTo()`](ref:method/Player:GetAttachedTo) | What they are fastened to and how (`AttachOptions`), or nil. |
| [`player:GetAttached()`](ref:method/Player:GetAttached) | The players fastened to this player. |
| [`Player.OnDetached(fn)`](ref:hook/Player.OnDetached) | `fn(player, target, reason)` when one is let go. |

The options, each of which may be left out:

| Option | What it does |
| --- | --- |
| `bone` | A bone of the target: its name as the game has it, or its 32-bit tag. Nil is the target's origin. |
| `offset` | A `Vector3`: metres from the bone, in its space. Zero if left out. |
| `rotation` | A `Vector3`: degrees, in the bone's space. Zero if left out. |
| `collision` | Whether the fastened player collides with the world. False if left out: they pass through everything while fastened. |

`AttachTo` refuses with [`'gone'`](ref:reason/gone) (either is not here),
[`'not-spawned'`](ref:reason/not-spawned) (either player is not in the world),
[`'dead'`](ref:reason/dead) (the target is a dead player or ped), [`'bucket'`](ref:reason/bucket)
(not in one routing bucket), [`'too-far'`](ref:reason/too-far) (more than 50 m apart) or
[`'invalid'`](ref:reason/invalid) (themselves, or the target is fastened to them, directly or
through others).

What ends it, and what `Player.OnDetached` hears:

| What happened | `reason` |
| --- | --- |
| A resource called `player:Detach()` | `'detached'` |
| The target was deleted, or that player left (`target` is nil) | `'target-gone'` |
| The target, a player or a ped, died | `'target-died'` |
| They are no longer in one routing bucket | `'bucket'` |
| A resource spawned them (`player:Spawn`) | `'spawned'` |
| A resource moved them (`player:SetPosition`) or put them in a vehicle (`player:PutInVehicle`) | `'moved'` |

- **Their own death does not let them go:** carrying someone who is down is the point. When the
  fastened player leaves, only [`Player.OnLeft`](ref:hook/Player.OnLeft) is heard.
- **No seat while fastened:** their game's request for a seat is refused as `attached`, and
  [`Vehicle.OnEntering`](ref:hook/Vehicle.OnEntering) is not asked. `player:PutInVehicle` lets them
  go first. A target who gets into a vehicle keeps who is fastened to them: what an escort does at
  a car is yours to decide (let go, then seat them).
- **One thing at a time:** a player is fastened to one thing (a new `AttachTo` replaces it), any
  number may be fastened to one target, and chains go up to 8 deep.
- **Shown where both are:** a game attaches the two once it shows both. Someone who sees only one
  of them sees that one move as usual, and a player attached to something their own game does not
  show stays where they are until it does: attach them near.
- **Carried or attached, not both:** attaching a player who is [carried](#carrying-another-player)
  ends the carry (`'dropped'`), and `player:Carry` of a player who is attached lets them go first
  (`'detached'`).
- **Kept with the seat** through a reconnect within the 60 seconds. A respawn lets them go
  (`'spawned'`): attach them again after it if you want.
- **The pose is yours:** play an animation on each with
  [`player:PlayAnimation`](ref:method/Player:PlayAnimation) (hands behind the back, carried over a
  shoulder). This page names no clip, as none has been checked in this game yet.

An escort: the arrested player walks half a metre in front of the officer, and is let go when
the officer goes down (put them in [handcuffs](#handcuffs) too with `player:SetCuffed`):

```lua
Command.Register('cuff', function(officer, args)
    local suspect = Player.Get(args[1])
    if not officer or not suspect then return end
    local ok, why = suspect:AttachTo(officer, { offset = Vector3(0.0, 0.5, 0.0) })
    if not ok then print('Could not cuff: ' .. why) end
end, { params = { { name = 'id', type = 'integer' } }, restricted = true })

Command.Register('uncuff', function(officer)
    if not officer then return end
    for _, suspect in ipairs(officer:GetAttached()) do suspect:Detach() end
end)

Player.OnDetached(function(player, target, reason)
    if reason == 'target-died' then print(player.Name .. ' got away') end
end)
```

A seat on an object, such as a bench (fastened to the object's origin, raised and turned):

```lua
local bench = Object.Create(Hash.Model('your_bench_model'), Vector3(120.0, -1300.0, 29.0))

Command.Register('sitbench', function(player)
    if not player then return end
    player:AttachTo(bench, { offset = Vector3(0.0, 0.0, 0.5), rotation = Vector3(0.0, 0.0, 180.0) })
end)
```

Objects and vehicles are fastened the same way: a prop in a hand, a car on a truck. See
[Peds, objects, doors and pickups](peds-and-objects.md#a-prop-in-a-hand-a-car-on-a-truck).

[`Model.GetBones`](ref:function/Model.GetBones) lists the bone names of a vehicle's or an object's
model.

This is built on the server and in the game client, and **not tried in the game yet**: whether a
fastened person can walk off on their own is still to be checked in the game.

## Vehicles

| Method | Returns |
| --- | --- |
| [`player:GetVehicle()`](ref:method/Player:GetVehicle) | The shared vehicle they sit in, or nil. |
| [`player:GetSeat()`](ref:method/Player:GetSeat) | Their seat: -1 the driver's, 0 and up the passengers'; nil when they sit in no shared vehicle. |
| [`player:PutInVehicle(vehicle, seat?)`](ref:method/Player:PutInVehicle) | Seats them at once, in the driver's seat if `seat` is left out (-1 to 15). |
| [`player:LeaveVehicle(options?)`](ref:method/Player:LeaveVehicle) | Orders them out: a moving vehicle stops first, or with `{ jump = true }` they jump out at once. `false` when they sit in none. [`Vehicle.OnLeft`](ref:hook/Vehicle.OnLeft) follows. |

`player:PutInVehicle` is the server's forced seat: a locked door does not stop it, and neither
does the distance. Whoever had the seat is put out, and [`Vehicle.OnEntered`](ref:hook/Vehicle.OnEntered)
follows. It returns `true`, or `false` and a reason: [`'not-spawned'`](ref:reason/not-spawned),
[`'bucket'`](ref:reason/bucket) when the vehicle is in another routing bucket, or
[`'gone'`](ref:reason/gone).

```lua
Command.Register('car', function(player)
    if not player then return end
    local vehicle = Vehicle.Create('airbus', player:GetPosition())
    player:PutInVehicle(vehicle)
end)
```

Everything else about vehicles is on [Vehicles](vehicles.md).

## Routing buckets

[`player:GetBucket()`](ref:method/Player:GetBucket) gives the [routing bucket](routing-buckets.md)
a player is in (nil once they left), and [`player:SetBucket(bucket)`](ref:method/Player:SetBucket)
moves them to another, by a [`Bucket`](ref:class/Bucket) or its number. They leave any seat, and
what their game kept in the world is handed to others in the bucket they left.

```lua
Command.Register('alone', function(player)
    if not player then return end
    player:SetBucket(1000 + player.Id)
    print(player.Name, 'is now in', player:GetBucket())
end)
```

## Ping

[`player:GetPing()`](ref:method/Player:GetPing) is the round trip to their game in milliseconds,
as the server's connection to it measures it from its own traffic. Reading it sends nothing, so a
script may read it as often as it likes. It is nil once they left and while their game is
reconnecting.

```lua
Command.Register('ping', function(player)
    if not player then return end
    print(player.Name, 'ping:', player:GetPing(), 'ms')
end)
```

## Time online

[`player:GetTimeOnline()`](ref:method/Player:GetTimeOnline) is how long they have been on the
server, in whole seconds, counted from when their game joined. A game that takes its seat back
after a dropped connection keeps its time. It is nil once they left and while their game is
reconnecting.

```lua
Command.Register('playtime', function(player)
    if not player then return end
    local seconds = player:GetTimeOnline() or 0
    print(player.Name, 'has played for', seconds // 60, 'minutes')
end)
```

## Identifiers and permissions

[`player:GetIdentifiers()`](ref:method/Player:GetIdentifiers) gives their identifiers, the account
first:

| | Identifier |
| --- | --- |
| First | `account:<portal account id>`: the same on every server, as `player.Account` |
| Second | `romevi:<profile>`: their ROME VI profile on this server |

The list is empty once they left. With `identifier.` in front, each names the player in an ACE:

```toml
[permissions.group.admin]
members = ["identifier.account:3f2a-77"]
```

[`player:IsAdmin()`](ref:method/Player:IsAdmin) says whether they are in `group.admin`, and
[`player:IsAllowed(object)`](ref:method/Player:IsAllowed) whether they are allowed an ACE object
such as `'command.kick'` (false once they left). See [Permissions](permissions.md).

```lua
Player.OnJoining(function(player)
    print(player.Name, 'is', player:GetIdentifiers()[1])
    if player:IsAdmin() then
        print(player.Name, 'is an admin')
    end
end)
```

## Kicking, and commands as the player

[`player:Kick(reason?)`](ref:method/Player:Kick) disconnects them; the reason, up to 256 bytes, is
shown to them. They leave with the reason `'kicked'`.

```lua
Command.Register('boot', function(admin, args)
    args[1]:Kick('Removed by an admin.')
end, { restricted = true, params = { { name = 'target', type = 'player' } } })
```

[`player:RunCommand(line)`](ref:method/Player:RunCommand) runs a command line as this player, with
their permissions: one line of up to 1023 characters, with or without the leading `/`. It runs
after this tick; what the command answers them reaches [`Command.OnReply`](ref:hook/Command.OnReply).
See [Commands](commands.md).

```lua
Player.OnSpawned(function(player)
    player:RunCommand('help')
end)
```

## Fire

[`player:SetOnFire(owner?)`](ref:method/Player:SetOnFire) sets a player alight; `owner` is the
player blamed for the damage. It returns `false` and [`'not-spawned'`](ref:reason/not-spawned),
[`'dead'`](ref:reason/dead) or [`'gone'`](ref:reason/gone) when it cannot. See
[Explosions, projectiles and fire](explosions-and-fire.md).

## In the player's game, and their profile

- [`player.Native`](ref:property/Player.Native) runs the game's natives in this player's game:
  [Natives](natives.md).
- [`player:Preload(what)`](ref:method/Player:Preload) loads models, animation dictionaries and
  collision in their game, and [`player:DisableControls(controls, pad?)`](ref:method/Player:DisableControls)
  disables game controls there until the task is cancelled: [In-game functions](in-game-functions.md).
- [`player:GetProfile(fields)`](ref:method/Player:GetProfile) asks the portal for fields of their
  ROME VI profile, which the player decides to share or not: [Player profiles](player-profiles.md).
- [`player:SetGameSystem(name, enabled?)`](ref:method/Player:SetGameSystem) turns a part of the
  game (the phone, a wheel, the police, a kind of place's icons) on or off in their game alone:
  [Game systems per player and bucket](game-systems.md).

A `Player` is also accepted wherever an entity of their game is wanted: as a native's ped or
entity argument, as a ped's target, as an argument of an in-game function. There is no separate
"player ped" to ask for.

## Ragdoll, walk and other body states

How a player's body falls, walks or crouches is their own game's: a resource calls the game's
natives in that player's game through [`player.Native`](ref:property/Player.Native). The server
stores none of it, so there are no methods for it. A shared ped's fall and fight style are the
server's: see [Peds, objects, doors and pickups](peds-and-objects.md#fights-styles-and-falls).

| To | Native |
| --- | --- |
| Know whether they are ragdolling | `PED.IS_PED_RAGDOLL(ped)`, `PED._IS_RAGDOLL_TIMER_ACTIVE_FOR_PED(ped)` |
| Allow or forbid falling over | `PED.SET_PED_CAN_RAGDOLL(ped, toggle)`, `PED.SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT(ped, toggle)`, `PED._SET_PED_RAGDOLL_ON_COLLISION(ped, toggle)` |
| Knock them down for a while | `TASK.TASK_KNOCKED_OUT(ped, duration, permanently)` |
| Crouch | `TASK.TASK_DUCK(ped, duration)` |
| Set or clear a walk style | `PED._SET_PED_WALK_STYLE(ped, walkStyle)`, `PED._CLEAR_PED_WALK_STYLE(ped)` |

```lua
Command.Register('steady', function(player)
    if not player then return end
    player.Native.Ped.SET_PED_CAN_RAGDOLL(player, false)
end)

Command.Register('isdown', function(player)
    if not player then return end
    return tostring(player.Native.Await.Ped.IS_PED_RAGDOLL(player))
end)
```

- **Not known yet**: which numbers `_SET_PED_WALK_STYLE` takes and what each looks like, and how
  to make a player ragdoll on demand (the game's `_REQUEST_RAGDOLL_FOR_PED` takes a struct whose
  fields nobody has found). None of these natives is tried in the game yet.
- **What the others see.** The other games draw each player's body as their own game posed it, so a
  fall or a walk shows without anything more.
- **After a respawn.** Whether the game keeps a walk style through a respawn or a change of
  model is not known yet; setting it again in [`Player.OnSpawned`](ref:hook/Player.OnSpawned)
  is right either way.

```lua
local walkStyle = {}  -- player -> the number they chose

Player.OnSpawned(function(player)
    if walkStyle[player] then
        player.Native.Ped._SET_PED_WALK_STYLE(player, walkStyle[player])
    end
end)
```

## What every game sees of the others

Each game sends its player's state 40 times a second ([`network.sync_rate`](ref:setting/sync_rate)): place, movement, model, vehicle and seat,
weapon, health and aim. It is sent the players within 250 m, as compact binary updates of what
changed.

Each player near you appears in your game as a **stand-in**: a ped of their model that walks,
runs and aims where they do, about 60 ms behind on a good connection. Your game measures each player's updates as
they arrive: a player whose updates come late or seldom (a poor connection, a slow game) is
drawn further behind, up to 250 ms, so they still move smoothly instead of stopping and
hurrying; once their line is steady again the delay comes back down slowly. When an update is
late, the stand-in goes on the way its player went and then over to where they are; it jumps
only when the player was put somewhere else. A player standing
still is sent to the others at most four times a second; their first move goes at once. A stand-in cannot be hurt or pushed around by
your game on its own; what happens to the player is the server's decision (see
[Fights and damage](fights.md)).

A player who sits down on a bench, a chair or another of the game's seats (or leans on a rail)
is seen sitting there: their game tells the server where the seat is once they have settled,
the server checks the seat is where the player is and tells every game, and each game has that
player's stand-in sit on the same seat with the game's own scenario, getting up when the player
does. A stand-in also gets up when its player is moved away, dies or gets in a vehicle. Nothing
in a resource is needed for this.

Only the players of the same [routing bucket](routing-buckets.md) are sent: a player moved to
another bucket vanishes from the others' games, wherever they stand, and sees that bucket's
players instead.

A resource can keep a player out of every other game with
[`player:SetHidden(true)`](ref:method/Player:SetHidden), for an admin who watches unseen: see
[Hiding a player or an entity from everyone](visibility.md#hiding-a-player-or-an-entity-from-everyone).

## What a character looks like

A player is the game's story character until a resource makes them a person of their own with
[`player:SetSkin`](ref:method/Player:SetSkin): a model, the pieces of its wardrobe and how tall
they stand, made in their game and seen so by everyone, and kept for their portal account. What a model can wear,
by category, comes from [`Wardrobe`](ref:class/Wardrobe): a clothing menu builds itself from it.
See [Characters and clothing](characters.md).

## Leaving

[`Player.OnLeft`](ref:hook/Player.OnLeft) hears a player go, with a reason:

| Reason | When |
| --- | --- |
| `'left'` | They left on purpose: **Leave the server**, another server, quitting the game or closing its window, or closing the launcher, which online play needs. Heard at once. |
| `'disconnected'` | Their connection was lost and they did not come back in time. |
| `'kicked'` | A resource (`player:Kick`) or the server (the console's [`kick`](ref:command/kick), a ban) removed them. |
| `'reconnected'` | Their game came back. `Player.OnJoining` follows for the **same** object, and they need a new spawn, which [puts them where they were](#spawning). |
| `'crashed'` | Their game crashed or was ended from outside, or closed itself after a fault. Heard at once when their game or launcher could still say so. |

To act on every player who is gone for good, look for anything but `'reconnected'`, as the example
below does. The reason is what the player's own game or launcher says: good for a message or a
statistic, never proof of anything.

A player who switches to another server from the launcher is heard as `'left'`, once,
when their game leaves. Nothing of your resource survives in their game, whether the launcher
restarts it or it switches in place: your pages, in-game functions, entities, blips, streamed
files and the settings your server gave the game are all gone before the next server's start.
When they come back, they join afresh: never count on state left in their game from another
server, or from an earlier visit to yours.

Once a player has left, the object's `Id`, `Name` and `Account` still read.
[`player:IsConnected()`](ref:method/Player:IsConnected) is false, `Get...` methods return nil,
`Is...` methods false, and methods that would change something do nothing and return `false`
and [`'gone'`](ref:reason/gone). A script that waited (a timer, a database call) can always use
the object safely.

```lua
local joinedAt = {}

Player.OnJoining(function(player)
    joinedAt[player] = joinedAt[player] or Timer.Now()
end)

Player.OnLeft(function(player, reason)
    if reason == 'reconnected' then return end
    local since = joinedAt[player] or Timer.Now()
    print(player.Name, 'played', (Timer.Now() - since) // 1000, 'seconds')
    joinedAt[player] = nil
end)
```
