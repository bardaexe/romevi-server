---
title: Vehicles
description: Shared vehicles with the Vehicle class and the Entity methods - creating and finding them, seats, locks, health, plates, dirt, the engine lock, who simulates them, refusing cars and seats, and when they leave the world.
audience: developers
order: 20
section: The shared world
---

# Vehicles

Vehicles are shared. Everyone sees the same car in the same place, its driver's game drives it,
and the server decides who sits where. A resource creates, moves, locks and deletes vehicles with
the [`Vehicle`](ref:class/Vehicle) class, and may refuse a seat or a car with a hook.

A vehicle is an [`Entity`](ref:class/Entity), as peds, objects and pickups are: everything on
this page under "Entity" works on all four (see [Peds, objects, doors and
pickups](peds-and-objects.md)). Players are not entities.

Shared vehicles are built on the server and in the game, and have not been tried in the game
yet.

## What the server keeps

For each vehicle: its id (1048576 and up, so never a player's), its model, where it is and how it
is, who sits in which seat, and which player's game simulates it.

- **The driver's game simulates it.** The other games show a copy that follows it.
- When the driver gets out, their game keeps it until they are 200 m away or gone. Then the
  nearest player within 150 m takes it, or nobody, and it rests where it is.
- Each game hears of the vehicles within 250 m of its player. A vehicle at rest costs nothing on
  the network.
- Collisions are the game's: shared cars crash into each other and into players.

A vehicle that belongs to a player, comes back when they call it and is there after a restart is a
[personal vehicle](personal-vehicles.md).

Resources can keep their own named values on a vehicle, such as its owner or its fuel, that
every resource reads: see [Entity data](entity-data.md).

## Creating a vehicle

[`Vehicle.Create(model, position, heading?)`](ref:function/Vehicle.Create) makes a new vehicle
and returns it. The heading is in degrees; a `Vector4` gives the position and the heading in one.

```lua
Command.Register('car', function(player)
    if not player then return end
    local vehicle = Vehicle.Create('airbus', player:GetPosition())
    player:PutInVehicle(vehicle)
end)
```

- `model` is the model's name (`'airbus'`) or its 64-bit key,
  [`Hash.Model(name)`](ref:function/Hash.Model). [`Hash.Of`](ref:function/Hash.Of) is a 32-bit
  hash of a name and is not a model key. A key is a Lua integer with all 64 bits, often negative:
  compare keys with `==`.
- It never returns nil. It raises when the server or the resource is at its entity limit, or the
  place is off the map: wrap it in `pcall` where that can happen.
- A resource has at most [`resource_entity_limit`](ref:setting/resource_entity_limit) vehicles,
  peds and objects at once (1024 unless the owner changes it). The server holds at most 4096
  entities in all.

A vehicle also comes into the world when a player drives off in a car from the streets: their
game proposes it, and the server takes it unless a resource refuses
([`Vehicle.OnProposed`](ref:hook/Vehicle.OnProposed), below). A player brings in at most 4 at a
time.

## Finding vehicles

| Call | Returns |
| --- | --- |
| [`Vehicle.Get(id)`](ref:function/Vehicle.Get) | The vehicle with this id, or nil (also when the id is another kind of entity). |
| [`Vehicle.All()`](ref:function/Vehicle.All) | Every shared vehicle, by id. |
| [`Entity.Get(id)`](ref:function/Entity.Get) | The entity with this id, as an object of its own class: a `Vehicle`, `Ped`, `Object` or `Pickup`, or nil. |
| [`Entity.All()`](ref:function/Entity.All) | Every shared entity, by id. |

There is one object per vehicle: the same vehicle is always the same object, so vehicles compare
with `==` and work as table keys. Its properties never change:

| Property | Meaning |
| --- | --- |
| [`vehicle.Id`](ref:property/Entity.Id) | Its id, the same in every resource. |
| [`vehicle.Kind`](ref:property/Entity.Kind) | `'vehicle'` (a ped's is `'ped'`, an object's `'object'`, a pickup's `'pickup'`). |
| [`vehicle.Model`](ref:property/Entity.Model) | Its 64-bit model key. |

```lua
Command.Register('airbuses', function()
    local count = 0
    for _, vehicle in ipairs(Vehicle.All()) do
        if vehicle.Model == Hash.Model('airbus') then
            count = count + 1
        end
    end
    print(count, 'airbuses in the world')
end)
```

## Place and movement

These are `Entity` methods: they work on every vehicle, ped, object and pickup.

| Method | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:GetPosition()`](ref:method/Entity:GetPosition) | `Vector3?` | Where it is. |
| [`vehicle:SetPosition(position)`](ref:method/Entity:SetPosition) | `boolean, reason?` | Puts it there in every game, its driver's included. |
| [`vehicle:GetHeading()`](ref:method/Entity:GetHeading) | `number?` | Its heading, in degrees. |
| [`vehicle:SetHeading(heading)`](ref:method/Entity:SetHeading) | `boolean, reason?` | Turns it; its pitch and roll stay. |
| [`vehicle:GetRotation()`](ref:method/Entity:GetRotation) | `Vector3?` | Its pitch (`x`), roll (`y`) and heading (`z`), in degrees from -180 to 180. |
| [`vehicle:SetRotation(rotation)`](ref:method/Entity:SetRotation) | `boolean, reason?` | Turns it whole: pitch, roll and heading, each brought into -180 to 180. |
| [`vehicle:GetVelocity()`](ref:method/Entity:GetVelocity) | `Vector3?` | Its velocity, in metres per second. |
| [`vehicle:SetVelocity(velocity)`](ref:method/Entity:SetVelocity) | `boolean, reason?` | Sets it. |
| [`vehicle:GetSpeed()`](ref:method/Entity:GetSpeed) | `number?` | Its speed, in metres per second. |
| [`vehicle:GetBucket()`](ref:method/Entity:GetBucket), [`vehicle:SetBucket(bucket)`](ref:method/Entity:SetBucket) | | Its routing bucket (see [Routing buckets](routing-buckets.md)). |

Every change a resource makes is the server's word, and reports the simulating game made before
the change are dropped. That game takes up only what the resource changed and goes on with the
rest: a car whose heading, rotation, engine, health or door a resource changes at speed drives on
from where it is, and is never put back to where the server last had it. Only `SetPosition` moves
it, and `SetVelocity` changes how fast it goes. When another game takes a vehicle over, that game
starts from the whole of the server's state.

`GetHeading()` is always `GetRotation().z`. A car upside down is a roll of 180:

```lua
Command.Register('flip', function(player)
    if not player then return end
    local vehicle = player:GetVehicle()
    if not vehicle then return 'You are not in a vehicle' end
    local rotation = vehicle:GetRotation()
    vehicle:SetRotation(Vector3(rotation.x, rotation.y + 180.0, rotation.z))
end)
```

## How other games show a vehicle

One game drives a vehicle (see [Who made it, and who simulates it](#who-made-it-and-who-simulates-it));
every other game near it shows a copy, which follows what that game reports:

- **On wheels**, the copy is pushed by the driver's velocity, with a small correction toward where
  the driver's car is, and left to its own wheels and suspension: it leans in corners, dips when
  it brakes and rides over kerbs as the driver's car does. When it is too far off (12 metres at
  rest, more the faster it goes) or has fallen under the road, it is put in place at once.
- **Aircraft** (helicopters and planes) are flown on three axes: pushed toward the pilot's place,
  turned toward the pilot's pitch, roll and heading, and held up against their weight. A landed
  aircraft at its place is left alone. A running aircraft's rotors and propellers turn at full
  speed. Put in place at once past 30 metres off.
- **Boats** are pushed as cars are, and anchored while the driver's boat is still, so they do not
  drift.
- **What it shows** follows its driver: headlights and high beams, brake lights, the left and right
  indicators and the hazard lights, the siren, the horn, and each door, the hood and the boot open
  or shut. A parked car with nobody at the wheel shows no lights, siren or horn; its doors still
  follow its simulating game (see [Doors](#doors)).
- **The driver's controls** (steering, throttle, brake and handbrake) are copied to cars, quads and
  motorbikes, so their wheels turn and spin as the driver's do, standing still too.

None of this is a resource's to set or read: the server passes it on as the driver's game reports
it and decides nothing by it. A resource that moves a vehicle
([`vehicle:SetPosition`](ref:method/Entity:SetPosition) and the like) still puts it in place in
every game.

This is new and not yet tried in the game; how well each part looks needs checking there. What
each game did is written to its `framework.log` (see
[Debugging](debugging.md#in-a-players-game)).

## Health, engine and wrecks

| Method | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:GetEngineHealth()`](ref:method/Vehicle:GetEngineHealth), [`vehicle:SetEngineHealth(health)`](ref:method/Vehicle:SetEngineHealth) | `number?`; `boolean, reason?` | The engine's health, -4000 to 1000. |
| [`vehicle:GetBodyHealth()`](ref:method/Vehicle:GetBodyHealth), [`vehicle:SetBodyHealth(health)`](ref:method/Vehicle:SetBodyHealth) | `number?`; `boolean, reason?` | The body's health, 0 to 1000. |
| [`vehicle:IsEngineOn()`](ref:method/Vehicle:IsEngineOn), [`vehicle:SetEngineOn(on)`](ref:method/Vehicle:SetEngineOn) | `boolean`; `boolean, reason?` | Whether the engine runs; starts or stops it. A locked engine is not started: `false, 'engine-locked'` (see [Locking the engine](#locking-the-engine)). |
| [`vehicle:Destroy()`](ref:method/Vehicle:Destroy) | `boolean, reason?` | Wrecks it; it stays in the world as a wreck. |
| [`vehicle:IsDestroyed()`](ref:method/Vehicle:IsDestroyed) | `boolean` | Whether it is a wreck. |

A value out of range is a mistake and raises. A vehicle's health, and whether it is a wreck, are
its simulating game's word: that game's physics damages it. The server computes no damage to
vehicles itself.

The owner's setting [`vehicle_repair_from_game`](ref:setting/vehicle_repair_from_game) says whether
that game may also raise the health. With `off` it only falls in a game's reports, so a repair is
your resource's: set the health with the methods above.

```lua
Command.Register('fix', function(player)
    if not player then return end
    local vehicle = player:GetVehicle()
    if vehicle then
        vehicle:SetEngineHealth(1000)
        vehicle:SetBodyHealth(1000)
    end
end)
```

## Doors

The server keeps every door of a vehicle open or shut, and every game shows them so: the four
side doors, the hood, the boot and any further door the model has.

| Method | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:IsDoorOpen(door)`](ref:method/Vehicle:IsDoorOpen) | `boolean` | Whether the server has that door open. False when the vehicle is gone. |
| [`vehicle:GetOpenDoors()`](ref:method/Vehicle:GetOpenDoors) | `integer[]` | The open doors' numbers, rising. Empty when none is open or the vehicle is gone. |
| [`vehicle:SetDoorOpen(door, open)`](ref:method/Vehicle:SetDoorOpen) | `boolean, reason?` | Opens or shuts it in every game. `gone`, or `destroyed` for a wreck. |

A door is the game's number, 0 to 31; any other number raises:

| Door | Number |
| --- | --- |
| Front left | 0 |
| Rear left | 1 |
| Front right | 2 |
| Rear right | 3 |
| Hood | 4 |
| Boot | 5 |
| A vehicle's further doors | 6 to 31 |

These numbers were read on one car; whether a two-door car, a van or a motorbike uses them the
same way, and which number each further door has, is not known yet (the game's own missions open
door 17 most often). Open the door in the game and look at `GetOpenDoors`.

- The game that drives the car opens or shuts that door alone and drives on: a door opened at
  speed does not set the car back. While the door swings, the server keeps it as the resource
  set it, so no game sees it go back.
- A player who opens or shuts a door by hand changes it too: the game that simulates the car tells
  the server, parked or driven. There is no hook for it; a resource that needs to know reads
  `IsDoorOpen`.
- A door the model lacks, or one torn off, takes the value and shows nothing, and reads as shut
  again once a game simulates the vehicle. Each game asks its copy which doors it has and touches
  only those.
- A car nobody is near keeps its doors: a player who comes to it finds them as the server has
  them.
- One door is open or shut: there is no angle, no "keep open" and no "held shut". Those stay the
  game's own natives, which a script calls in a player's game.

```lua
local BOOT = 5

Command.Register('openboot', function(player)
    if not player then return end
    local vehicle = player:GetVehicle()
    if not vehicle then return 'You are not in a vehicle' end
    local ok, why = vehicle:SetDoorOpen(BOOT, true)
    if not ok then return 'Could not open it: ' .. why end
end)
```

## Where its parts are

`car:GetBonePosition('boot')`, `'bonnet'`, `'engine'`, `'fuel_cap'`, `'door_dside_f'` (the driver's door),
`'wheel_lf'` or `'seat_pside_f'` say where that part of a car is: see
[Bones and sizes](peds-and-objects.md#bones-and-sizes).

## Towing

[`vehicle:AttachTo(truck, { offset = ... })`](ref:method/Vehicle:AttachTo) hangs a vehicle on another
one, the same in every game, until [`vehicle:Detach()`](ref:method/Vehicle:Detach): see
[A prop in a hand, a car on a truck](peds-and-objects.md#a-prop-in-a-hand-a-car-on-a-truck).

## Fuel

The game has fuel of its own: an engine that runs, electric or not, slowly empties its vehicle's
tank, down to empty. How fast is the server owner's
[`vehicle_fuel_use`](ref:setting/vehicle_fuel_use): 1 is the game's own amount, 0 none at all.

The server holds what is in every tank, from `0.0` (empty) to `1.0` (full) in steps of 0.005. A
vehicle starts with the level its game gave it. From then on the level falls as the game that
simulates the vehicle uses fuel, and rises only by the server's word. The next player who drives the
car goes on from the same level.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:GetFuel()`](ref:method/Vehicle:GetFuel) | `number?` | The level the server holds; nil until it is known, and for a vehicle without a tank. |
| [`vehicle:SetFuel(level)`](ref:method/Vehicle:SetFuel) | `boolean, reason?` | Sets it in every game, 0 to 1; another level raises. |

```lua
Command.Register('refuel', function(player)
    local vehicle = player and player:GetVehicle()
    if vehicle then vehicle:SetFuel(1.0) end
end)
```

Use `SetFuel`, not `_SET_PETROL_LEVEL_FRACTION` in one player's game: a level that rises there without
the server's word is put back within seconds. With an empty tank the engine goes off and the car rolls
out. Filled up again, the engine stays off until the driver starts it.

### At the game's gas stations

> The game does not offer its pumps on a server yet, so nobody can fill up at one so far. The server's
> side is ready for when it does.

While the owner's [`gas_stations`](ref:setting/gas_stations) is on (it is off unless they turn it on), a
player can fill up a car that stands still at one of the game's gas stations. The server knows where
those are, and the price is the server's: the litres that went in, times the owner's
[`fuel_price`](ref:setting/fuel_price). The game that simulates the car only says that it was filled up;
what it says of a price does not count.

[`Player.OnMoneyChanging`](ref:hook/Player.OnMoneyChanging) is asked first, with the cause
`'purchase'`. It is paid in cash, and what that lacks from the bank. When a resource refuses it, or the
player has too little, nothing is paid and the tank goes back to what it held. It costs nothing on a
server that keeps no money and for a player without a portal account.
[`Vehicle.OnFilledUp`](ref:hook/Vehicle.OnFilledUp) hears each one that went through:

```lua
Vehicle.OnFilledUp(function(vehicle, player, fillUp)
    -- from and to: 0 is an empty tank, 1 a full one. cost: whole dollars.
    print(('%s filled up from %.2f to %.2f for $%d'):format(player.Name, fillUp.from, fillUp.to, fillUp.cost))
end)
```

A tank counts as one of 50 litres until the games of two players with an account said the same size for
the vehicle's model; from then on it is that size.

### A fuel system of your own

Set `vehicle_fuel_use 0`, so the game's tank does not empty beside yours, and leave `gas_stations`
off when your resource has pumps of its own. Keep the level in the vehicle's
[entity data](entity-data.md), so every resource reads the same number and a HUD hears each change
with [`Entity.OnDataChanged`](ref:hook/Entity.OnDataChanged). The resource's own timer burns it
while the engine runs:

```lua
-- Litres a second at a standstill with the engine on, and more for each metre a second.
local IDLE_BURN, BURN_PER_SPEED = 0.01, 0.002

Timer.Every(1000, function()
    for _, vehicle in ipairs(Vehicle.All()) do
        local level = vehicle:GetData('fuel')
        if level and vehicle:IsEngineOn() then
            level = math.max(0, level - IDLE_BURN - BURN_PER_SPEED * (vehicle:GetSpeed() or 0))
            vehicle:SetData('fuel', level)
        end
    end
end)
```

## Repair at the game's gas stations

> The game does not offer its gas stations on a server yet, so nobody can buy a repair at one so far.
> The server's side is ready for when it does.

A gas station's menu sells the game's own Repair, and a player buys it there as in single player: at
the game's own price, from the game's own cash and bank. Those are the money your server keeps: the
game's payment reaches the server as any other money the game takes, and is booked and saved as a
`'spend'` ([Money](money.md)). The owner's [`vehicle_repair_service`](ref:setting/vehicle_repair_service)
(on by default) and [`gas_stations`](ref:setting/gas_stations) must both be on.

The player's game says that the station repaired the car; the server decides whether it counts. It
does when the car stands still at one of the game's gas stations with that player in it or beside it,
and was not repaired there in the last 10 seconds. The player's game need not be the one that
simulates the car. A repair that counts is the server's own, the same as
[`vehicle:Repair`](ref:method/Vehicle:Repair): every game shows the car whole, its engine and body
health are full, and [`Vehicle.OnConditionChanged`](ref:hook/Vehicle.OnConditionChanged) hears of the
parts that came back. One that does not count is undone in the buyer's game a few seconds later.

- Refusing the payment in [`Player.OnMoneyChanging`](ref:hook/Player.OnMoneyChanging) gives the money
  back, but the car stays repaired: the two come from the game at different moments.
- To have no repairs at the stations, for a server with mechanics of its own, turn the service off: for
  everyone with the setting, or for one player or one routing bucket. Off, the game does not offer the
  row.

```lua
-- No station repairs in the main world: the mechanics' resource repairs cars there.
Bucket.Get(0):SetGameSystem('vehicle_repair_service', false)
```

## Seats

Seats are the game's numbers: `-1` is the driver's, `0` to `15` the passengers'. A seat is asked
for by the player's game and given by the server. It must be free, the vehicle unlocked, the
player within 10 m, and no resource may refuse it.

The game's enter button heads for the driver's seat. When another player holds the seat it heads
for (most often the driver's), the player's game stops there instead of pulling them out and
asks for the first free passenger seat; once the server gives it, the player is put in it. So a
resource sees that request as an ordinary request for a passenger seat. With no free seat
nothing is asked.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:GetOccupant(seat)`](ref:method/Vehicle:GetOccupant) | `Player\|Ped\|nil` | Who sits in a seat. |
| [`player:GetVehicle()`](ref:method/Player:GetVehicle), [`player:GetSeat()`](ref:method/Player:GetSeat) | `Vehicle?`, `integer?` | The vehicle the player sits in, and the seat. |
| [`player:PutInVehicle(vehicle, seat?)`](ref:method/Player:PutInVehicle) | `boolean, reason?` | Seats them at once, in the driver's seat if `seat` is left out; whoever had the seat is put out. Their game does it. |
| [`player:LeaveVehicle(options?)`](ref:method/Player:LeaveVehicle) | `boolean` | Takes them out; their game is ordered to. A moving vehicle stops first; with `{ jump = true }` they jump out at once and it goes on (a fall from a fast car can hurt or kill). `false` when they sit in none. |
| [`vehicle:IsLocked()`](ref:method/Vehicle:IsLocked), [`vehicle:SetLocked(locked)`](ref:method/Vehicle:SetLocked) | `boolean`; `boolean, reason?` | Whether it is locked; locks or unlocks it. A locked vehicle's seats are refused to anyone outside it, and its wheel to anyone but whoever was at it before the lock. A passenger cannot move over to it. |

`player:PutInVehicle` is the server's own seat: no lock and no distance stop it. It answers
`false` with [`'gone'`](ref:reason/gone) (the player or the vehicle is gone),
[`'not-spawned'`](ref:reason/not-spawned) (the player is not in the world) or
[`'bucket'`](ref:reason/bucket) (the vehicle is in another routing bucket). Peds have their own
seat methods (see [Peds, objects, doors and pickups](peds-and-objects.md)).

```lua
Vehicle.OnEntered(function(vehicle, player, seat)
    if seat == -1 then
        vehicle:SetLocked(true)
        print(player.Name, 'locked', vehicle)
    end
end)
```

## Radio

Every shared vehicle has a radio station that every game near it plays, so the passengers and the
players around hear what the driver hears. The driver tunes it with the game's own radio
controls, and the server keeps what they chose. A resource can tune it too; the driver can tune
it again afterwards, and the last choice wins.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:GetRadioStation()`](ref:method/Vehicle:GetRadioStation) | `integer\|'off'\|'server'\|nil` | The station: the hash of the game's name for it, `'off'`, `'server'` for the server's own station, or nil when nothing is known yet. |
| [`vehicle:SetRadioStation(station)`](ref:method/Vehicle:SetRadioStation) | `boolean, reason?` | Tunes it for everyone: a station's name or hash, `'off'`, `'server'`, or nil to leave it to the games again. |

The **server's own station** is a stream on the web that the owner names in `server.toml`
([`radio_station_url`](ref:setting/radio_station_url) and
[`radio_station_name`](ref:setting/radio_station_name)). A car tuned to `'server'` turns the
game's radio off and plays the stream instead: loudest in the car, a little softer just outside
it, and fading out 25 m away. Each player's game fetches the stream itself, so it must be an
`https://` address on a host name. A player hears it only if they allowed its site for your
server before they joined, as for the sites your pages list; otherwise it is silent for
them. A driver can only leave the server's station with the game's own
controls (by tuning another station): only a resource puts a car on it.

```lua
Command.Register('serverradio', function(player)
    if not player then return end
    local vehicle = player:GetVehicle()
    if vehicle and player:GetSeat() == -1 then
        vehicle:SetRadioStation('server')
    end
end)
```

## Emergency vehicles

An emergency vehicle is one the game's traffic gives way to: in every player's game, the cars
the game drives pull over or stop for it as they do for a car with its siren on. It needs no
siren, lights or horn, and marking a car does not give it any: a police car's own siren and
lights work as usual, and the driver switches them with the game's controls.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:IsEmergency()`](ref:method/Vehicle:IsEmergency) | `boolean` | Whether traffic gives way to it. |
| [`vehicle:SetEmergency(on)`](ref:method/Vehicle:SetEmergency) | `boolean, reason?` | Makes it an emergency vehicle (`true`) or an ordinary one (`false`). |

The server keeps the mark, as it keeps a lock or a radio station: players who join later see
traffic give way too, and so does a player whose game makes the car again (after it was out of
range) or who starts driving it. The mark lasts until `false` or until the vehicle is gone; it
does not end when the driver gets out. It changes only how other traffic drives; players' own
cars are not moved.

```lua
Vehicle.OnEntered(function(vehicle, player, seat)
    if seat == -1 and player:GetTeam() == 'police' then
        vehicle:SetEmergency(true)
    end
end)
```

## Plates

Every shared vehicle has one number plate, the same in every player's game. The game makes a
random one for a new car; the game that simulates the car reads it back and the server keeps it.
A resource can set its own, and once a car has a plate only a resource changes it. Every game
puts the server's plate on its copy within about a second, and puts it back if the game changes
it.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:GetPlate()`](ref:method/Vehicle:GetPlate) | `string?` | The plate the server holds, or nil until one is known. |
| [`vehicle:SetPlate(text)`](ref:method/Vehicle:SetPlate) | `boolean, reason?` | Puts `text` on the plate in every game: 1 to 8 letters (made upper-case), digits, spaces and other printable ASCII characters. Eight spaces is a blank plate. A text that is not a plate raises. |
| [`Vehicle.OnPlateChanged(fn)`](ref:hook/Vehicle.OnPlateChanged) | | `fn(vehicle, plate, previous)`: the plate became known or changed; `previous` is nil the first time. |

A car a resource made has no plate until a game simulates it, so `GetPlate` is nil right after
[`Vehicle.Create`](ref:function/Vehicle.Create): wait for `Vehicle.OnPlateChanged`, or set your
own. A car of the streets is shared with the plate its game made, and `OnPlateChanged` does not
fire for it. No native reads or writes a plate's text: each game reads and writes it in the game's
memory, and only on the game build the framework knows; another build leaves plates to each game
and says so in its `framework.log`.

```lua
-- Every car a resource makes gets the server's own plates, numbered.
local made = 0
Entity.OnCreated(function(entity, creator)
    if not Vehicle.Is(entity) or type(creator) ~= 'string' then return end
    made = made + 1
    entity:SetPlate(('RV%06d'):format(made % 1000000))
end)
```

## Dirt and washing

How dirty a car is is the same in every player's game, from `0.0` (clean) to `1.0` (the dirtiest
the game shows), in steps of 0.005. The car gets dirty as it is driven: the game that simulates
it reads its dirt every two seconds and says it when it changed by 0.04 or more, or went clean.
A resource sets it for everyone; `0` also washes the mud splatter off. Driven on, it gets dirty
again.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:GetDirt()`](ref:method/Vehicle:GetDirt) | `number?` | The dirt the server holds, or nil until a game read it or a resource set it. |
| [`vehicle:SetDirt(level)`](ref:method/Vehicle:SetDirt) | `boolean, reason?` | Sets it in every game, 0 to 1; another level raises. |

A reading the simulating game sends within three seconds of a resource's `SetDirt` is not taken,
so a car washed while it is driven stays washed. A car of the streets is shared with the dirt
its game read.

```lua
Command.Register('carwash', function(player)
    if not player then return end
    local vehicle = player:GetVehicle()
    if vehicle and (vehicle:GetDirt() or 0) > 0 then
        vehicle:SetDirt(0)
        return 'Clean again'
    end
end)
```

### Fireproof vehicles

A resource can keep a vehicle from catching fire or blowing up of itself, in every game: an
armoured van in a heist, a car in a race that should break but not burn.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:IsFireproof()`](ref:method/Vehicle:IsFireproof) | `boolean` | Whether a resource made it fireproof. |
| [`vehicle:SetFireproof(on)`](ref:method/Vehicle:SetFireproof) | `boolean, reason?` | Makes it fireproof, or lets it burn again. |

Every player's game keeps its copy's engine from catching fire and its petrol tank from
bursting, and the server takes no fire or explosion of the vehicle that a game reports. The
vehicle still takes damage and still breaks: once its engine's health is gone it is a wreck that
will not start, without an explosion. [`vehicle:Destroy()`](ref:method/Vehicle:Destroy) still
wrecks it.

```lua
Vehicle.OnEntered(function(vehicle, player, seat)
    if seat == -1 and player:GetData('job') == 'guard' then
        vehicle:SetFireproof(true)
    end
end)
```

Being fireproof is built and unit-tested, and not yet tried in the game.

### Held in place, and invincible

| Method | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:SetFrozen(on)`](ref:method/Vehicle:SetFrozen) | `boolean, reason?` | Holds it where it is in every game, or lets it go. `SetPosition` and `SetRotation` still move it. |
| [`vehicle:IsFrozen()`](ref:method/Vehicle:IsFrozen) | `boolean` | Whether a resource holds it. |
| [`vehicle:SetInvincible(on)`](ref:method/Vehicle:SetInvincible) | `boolean, reason?` | Nothing damages it in any game, or things do again. |
| [`vehicle:IsInvincible()`](ref:method/Vehicle:IsInvincible) | `boolean` | Whether a resource made it invincible. |

```lua
-- A car on show: it neither moves nor gets a scratch, and nobody gets in.
local function show(model, position)
    local car = Vehicle.Create(model, position)
    car:SetFrozen(true)
    car:SetInvincible(true)
    return car
end
```

The server holds both: it does not take a new place of a frozen vehicle, nor damage of an invincible
one, from any game. A resource's own calls (`SetBodyHealth`, `SetCondition`, `Destroy`) still count.
Not yet tried in the game.

## Alarm

A car's alarm sounds for every player near it, at the same car. The server keeps whether it
sounds: a player who comes near later hears it too.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:IsAlarmOn()`](ref:method/Vehicle:IsAlarmOn) | `boolean` | Whether its alarm sounds, as the server has it. |
| [`vehicle:SetAlarm(on)`](ref:method/Vehicle:SetAlarm) | `boolean, reason?` | Starts it in every game, or ends it. A wreck's does not start (`'destroyed'`). |

An alarm starts when a resource starts it, or when a player's game says one went off on its car:
the game that simulates the car, the game of a player who sits in it, or of one who stands within
30 metres of it. It ends in one of these ways, whichever comes first:

- the game's own alarm runs out in the game that simulates the car;
- a resource ends it;
- the car is wrecked or leaves the world;
- it has sounded for about two minutes (the game's own lasts one to two).

Each start and end is told to [`Vehicle.OnAlarmChanged`](ref:hook/Vehicle.OnAlarmChanged) with
its reason: `'game'` (the player's game that said it is the fourth argument: they were at or near
the car, which is no proof they set it off), `'resource'`, `'timeout'` or `'destroyed'`. A car
whose model has no alarm may take `SetAlarm(true)` and end at once with `'game'`.

```lua
Vehicle.OnAlarmChanged(function(vehicle, on, reason, player)
    if not on or reason ~= 'game' then return end
    local owner = vehicle:GetCreator()
    if Player.Is(owner) then
        owner:Notify('The alarm of your car went off')
    end
end)
```

A car that is not shared yet, such as a parked car of the streets nobody has driven, sounds only in
the game that has it. Once it is shared (a player drives off in it), it arrives sounding and every
game near hears it.

## Locking the engine

A resource can lock a car's engine: it is turned off, and it stays off for everyone, in every
game, whoever sits at the wheel, until the resource unlocks it. The door locks
([`SetLocked`](ref:method/Vehicle:SetLocked)) are separate.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:IsEngineLocked()`](ref:method/Vehicle:IsEngineLocked) | `boolean` | Whether it is locked. |
| [`vehicle:SetEngineLocked(locked)`](ref:method/Vehicle:SetEngineLocked) | `boolean, reason?` | Locks or unlocks it. Locking stops a running engine. |

While it is locked, [`vehicle:SetEngineOn(true)`](ref:method/Vehicle:SetEngineOn) answers
`false, 'engine-locked'`, and a game that has the engine running anyway is held to it being off:
every game stops it again, and the server keeps it off in what it tells the others. Unlocked, the
engine stays off until the driver starts it.

```lua
-- A key system: only the owner's engine starts. Your garage fills `owners`.
local owners = {} -- a vehicle's id: its owner's account

Vehicle.OnEntered(function(vehicle, player, seat)
    if seat ~= -1 then return end
    vehicle:SetEngineLocked(owners[vehicle.Id] ~= player.Account)
end)
```

Plates, dirt and the engine lock are built and unit-tested, and not yet tried in the game.

## Broken doors, tyres and windows

A door torn off, a burst tyre and a missing window are the same in every player's game, by
themselves: the game that simulates the car says what broke, the server keeps it, and every other
game breaks the same part of its copy. A player who comes near later sees the car as it is. Parts
only break as a car is driven; they come back when a resource repairs it.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:GetCondition()`](ref:method/Vehicle:GetCondition) | [`VehicleCondition`](ref:shape/VehicleCondition) | The broken parts: `{ doorsOff, tyresBurst, windowsGone }`, each a list of numbers in rising order. |
| [`vehicle:SetCondition(condition)`](ref:method/Vehicle:SetCondition) | `boolean, reason?` | Exactly these parts are broken, in every game. |
| [`vehicle:Repair()`](ref:method/Vehicle:Repair) | `boolean, reason?` | No part broken, no dents, engine and body health full. |

The numbers are the game's:

| List | Numbers | Which |
| --- | --- | --- |
| `doorsOff` | 0 to 31 | The doors, the bonnet and the boot among them, by the numbers of [Doors](#doors). |
| `tyresBurst` | 0 to 5 | The wheels. |
| `windowsGone` | 0 to 11 | The windows and the windscreens. A model has some of them. |

Which number is which part depends on the model and is still to be read in the game: break the part
and look at `GetCondition`.

The game cannot put one door or window back. When `SetCondition` leaves out a part that was
broken, every game repairs the whole car and then breaks the listed parts again, so its dents go
and its engine and body health are full too. A list you leave out is empty: `SetCondition({})` is a
repair of the broken parts. A car that is being driven keeps its place and its speed through all of
this. A wreck stays a wreck: both answer `false, 'destroyed'`.

```lua
-- A garage that gives a car back as damaged as it was stored.
local garage = {} -- an account: { model, condition }

Command.Register('store', function(player)
    local vehicle = player and player:GetVehicle()
    if not vehicle then return end
    garage[player.Account] = { model = vehicle.Model, condition = vehicle:GetCondition() }
    vehicle:Delete()
end)

Command.Register('fetch', function(player)
    local stored = player and garage[player.Account]
    if not stored then return end
    local vehicle = Vehicle.Create(stored.model, player:GetPosition())
    vehicle:SetCondition(stored.condition)
    garage[player.Account] = nil
end)
```

[`Vehicle.OnConditionChanged(fn)`](ref:hook/Vehicle.OnConditionChanged) says when a part broke or
came back:

```lua
Vehicle.OnConditionChanged(function(vehicle, condition, previous)
    if #condition.tyresBurst > #previous.tyresBurst then
        print(('Vehicle %d has a flat tyre'):format(vehicle.Id))
    end
end)
```

Dents, scratches and cracked glass are each game's own: they are not shared, and `Repair` removes
them. Broken parts are built and unit-tested, and not yet tried in the game.

## Refusing a seat or a car

Two hooks ask: a handler that returns `false` refuses, and any other result allows. One refusal
is enough, and every handler still runs. The answer is what the handler returns before it first
waits: a handler that waits first has allowed. The player's game is told why it was refused.

[`Vehicle.OnEntering(fn)`](ref:hook/Vehicle.OnEntering) asks before a player takes a seat:

```lua
Vehicle.OnEntering(function(vehicle, player, seat)
    if seat == -1 and player:GetTeam() ~= 'drivers' then
        return false
    end
end)
```

A player a resource fastened to something ([Attaching a player](players.md#attaching-a-player))
gets no seat from their game: it is refused as `attached` before `Vehicle.OnEntering` is asked.
`player:PutInVehicle` lets them go first, then seats them.

[`Vehicle.OnProposed(fn)`](ref:hook/Vehicle.OnProposed) asks before a car a player drove off in
from the streets becomes shared. The handler gets the player and a
[`VehicleProposal`](ref:shape/VehicleProposal): `{ model, position, heading }`, the model's
64-bit key, a `Vector3` and degrees. Refused, the car stays the player's game's own.

```lua
Vehicle.OnProposed(function(player, proposal)
    if proposal.position:Distance(Vector3(-990.0, -2700.0, 20.0)) < 30.0 then
        return false
    end
end)
```

## Hooks

| Hook | Handler | When |
| --- | --- | --- |
| [`Vehicle.OnProposed(fn)`](ref:hook/Vehicle.OnProposed) | `fn(player, proposal)` | **Asks.** A player's game wants to share a car it drove off in from the streets. |
| [`Vehicle.OnEntering(fn)`](ref:hook/Vehicle.OnEntering) | `fn(vehicle, player, seat)` | **Asks.** A player is about to take a seat. |
| [`Vehicle.OnEntered(fn)`](ref:hook/Vehicle.OnEntered) | `fn(vehicle, player, seat, fromSeat)` | A player sits in a seat. `fromSeat` is the seat they moved from inside this vehicle, or nil. |
| [`Vehicle.OnLeft(fn)`](ref:hook/Vehicle.OnLeft) | `fn(vehicle, player, seat)` | A player left a seat. |
| [`Vehicle.OnPedLeft(fn)`](ref:hook/Vehicle.OnPedLeft) | `fn(vehicle, ped, seat)` | A ped left a seat. |
| [`Vehicle.OnConditionChanged(fn)`](ref:hook/Vehicle.OnConditionChanged) | `fn(vehicle, condition, previous)` | A door, tyre or window broke, or a resource changed them. |
| [`Vehicle.OnAlarmChanged(fn)`](ref:hook/Vehicle.OnAlarmChanged) | `fn(vehicle, on, reason, player)` | Its alarm started or ended ([Alarm](#alarm)). |
| [`Vehicle.OnDestroyed(fn)`](ref:hook/Vehicle.OnDestroyed) | `fn(vehicle)` | It was wrecked: in its simulating game, or by `vehicle:Destroy()`. |
| [`Entity.OnCreated(fn)`](ref:hook/Entity.OnCreated) | `fn(entity, creator)` | An entity came into the world. `creator` is a `Player`, a resource's name, or nil. |
| [`Entity.OnRemoved(fn)`](ref:hook/Entity.OnRemoved) | `fn(entity, reason)` | An entity left the world. Its properties still read. |
| [`Entity.OnSimulatorChanged(fn)`](ref:hook/Entity.OnSimulatorChanged) | `fn(entity, simulator, previous)` | Another game simulates it now. Both are a `Player` or nil. |

The `Entity` hooks are for every kind of entity: check `entity.Kind` for vehicles only.

```lua
Entity.OnCreated(function(entity, creator)
    if entity.Kind == 'vehicle' and creator then
        print(entity, 'was brought in by', creator)
    end
end)
```

Why an entity left, in [`Entity.OnRemoved`](ref:hook/Entity.OnRemoved):

| Reason | Meaning |
| --- | --- |
| `'deleted'` | A resource deleted it. |
| `'abandoned'` | Nobody used it or came near for the server's time. |
| `'owner-left'` | The player who brought it in left. |
| `'resource-stopped'` | The resource that made it stopped. |
| `'dead'` | A ped was dead for the server's time. |
| `'collected'` | A pickup that does not come back was taken. |
| `'unseen'` | One of the streets' own had nobody near it. |
| `'bucket-closed'` | Its routing bucket was closed. |

## Who made it, and who simulates it

| Method | Returns | Meaning |
| --- | --- | --- |
| [`vehicle:GetCreator()`](ref:method/Entity:GetCreator) | `Player\|string\|nil` | The player whose game brought it in, the name of the resource that created it, or nil for one of the streets' own. |
| [`vehicle:GetSimulator()`](ref:method/Entity:GetSimulator) | `Player?` | The player whose game simulates it now, or nil. |
| [`vehicle:IsFromStreets()`](ref:method/Entity:IsFromStreets) | `boolean` | Whether it came from the game's own traffic (see [Shared streets](streets.md)). |
| [`vehicle:Exists()`](ref:method/Entity:Exists) | `boolean` | Whether it is still in the world. |
| [`vehicle:Delete()`](ref:method/Entity:Delete) | `boolean` | Removes it for everyone; whoever sat in it is out. `false` when it was already gone. |

A player who leaves is nil wherever a player would be: a car whose bringer left has a nil
creator.

Once a vehicle has left the world its properties still read, its `Get...` methods return nil, its
`Is...` methods return false, and anything that would change it returns `false, 'gone'`. That is
never an error.

**When that game stops answering.** A game can hang or load while its player is still connected.
What it says nothing about for 3 seconds goes to another game nearby, which goes on from there; this
holds for vehicles, peds and loose objects alike, and a vehicle goes with the peds in it. When no
other game is near, it **waits**: it stands where it is, in the air and on the water too, with
everything the server keeps of it (seats, health, damage, doors, a ped's task), and goes on as fast
as it was once a game can take it. While it waits `GetSimulator()` is nil and its speed is 0. A
vehicle a player drives stays that player's and stands still until their game answers.
[`Entity.OnSimulatorChanged`](ref:hook/Entity.OnSimulatorChanged) tells you of each change.

## When vehicles leave the world

A vehicle nobody sits in, with no player within 300 m, is **abandoned**. After
[`vehicle_abandon_seconds`](ref:setting/vehicle_abandon_seconds) (600 unless the owner changes it;
`0` never) it leaves the world. [`entity:SetLifetime(mode)`](ref:method/Entity:SetLifetime)
changes when it leaves by itself:

| Mode | Leaves the world |
| --- | --- |
| `'resource'` (the default) | When abandoned, and when the resource that made it stops. |
| `'creator'` | As `'resource'`, and also when the player who brought it in leaves. |
| `'forever'` | Only when a resource deletes it. It stays when its resource stops. |

```lua
Command.Register('keep', function(player)
    if not player then return end
    local vehicle = player:GetVehicle()
    if vehicle then
        vehicle:SetLifetime('forever')
    end
end)
```

**The server keeps no vehicle across a restart.** Saving cars is a resource's job: keep what you
need with [`Storage`](storage.md) (the model, the place, the heading, the lock) and create them
again when the resource starts. A vector saved with `Storage.Set` reads back as a table with `x`,
`y` and `z`, which every position argument takes.

```lua
local parkedAt = Storage.Get('parkedAt')
if parkedAt then
    local vehicle = Vehicle.Create('airbus', parkedAt)
    vehicle:SetLifetime('forever')
end
```

## Parts

**Every player sees a vehicle the same**: its colours, finish, livery, wheels, tints and body parts,
whether a resource chose them, a player bought them in one of the game's own shops, or the car came
from the streets with them. The game that simulates the vehicle reads what is on it, the server keeps
it, and a player who comes later gets it too. That needs the player's mod or launcher to be as new as this
server; with an older one a player sees what resources gave, and each car's own look otherwise.

Paint and liveries have calls of their own, [below](#paint-and-liveries).

[`vehicle:SetParts(parts)`](ref:method/Vehicle:SetParts) gives a vehicle parts every game shows: a
`preset` (one of the game's own versions of its model, such as a police or a taxi version, which
brings its own kit) and `parts` (the game's own vehicle parts, by name or hash: paint, liveries,
wheels, body parts, engines). [`vehicle:GetParts()`](ref:method/Vehicle:GetParts) gives them back,
and [`vehicle:ClearParts()`](ref:method/Vehicle:ClearParts) takes them away.

The [vehicle parts](/catalog/vehicle_parts) list of the game catalog has every part a vehicle of
the game carries, by slot; a vehicle's page in the catalog lists its own parts and its upgrades.

- Paint, tints, lights and liveries go on at once, also on a car that is driven. Body parts wait
  until it stands, and a preset until it also is empty.
- Only parts the game knows for that model are fitted: a part of another model, or one the game
  does not have, is left out.
- **A new call replaces the list.** A part of the old list that the new one leaves out is taken off.
  Parts the car came with stay. `ClearParts` takes off every part resources gave; the preset stays on
  a car until it is made again (no native undoes one).
- [`vehicle:AddParts(parts)`](ref:method/Vehicle:AddParts) and
  [`vehicle:RemoveParts(parts)`](ref:method/Vehicle:RemoveParts) change single parts, also ones the
  car came with, and leave the rest.
- [`vehicle:GetAllParts()`](ref:method/Vehicle:GetAllParts) is everything on the car, by hash. It is
  nil for the first seconds, until a game has read it.
- [`Vehicle.OnPartsChanged`](ref:hook/Vehicle.OnPartsChanged) tells when a player changed a car in
  one of the game's shops.
- A part's name may carry the shop prefix the game's shop items have, `vehiclemod_` or
  `vehiclepreset_`: it is dropped, as the part's key is the hash of its name without it. So
  `'vehiclemod_cmn_statmod_engine4'` and `'cmn_statmod_engine4'` are the same part.
- A player who comes near the car later is given its parts too. They go with the car.
- At most 256 parts, each once.

```lua
-- /dress <version> <part> <part>...: names or hashes of the game's own versions and parts.
Command.Register('dress', function(player, args)
    if not player then return end
    local vehicle = player:GetVehicle()
    if not vehicle then return print('Not in a vehicle') end
    local parts = {}
    for i = 2, #args do parts[#parts + 1] = tonumber(args[i]) or args[i] end
    print(vehicle:SetParts({ preset = tonumber(args[1]) or args[1], parts = parts }))
end)
```

### Paint and liveries

The game has no colour numbers and no free colours. Each colour, finish and tint is one of its own,
with a name: about 250 colours, from `alpine_white` to `race_yellow`, and 40 finishes, among them
`gloss`, `metallic`, `pearl`, `matte_solid`, `satin_metallic` and `metal_chrome`.
[`Vehicle.GetPaints(field)`](ref:function/Vehicle.GetPaints) lists the names for one field, with the
colour as `RRGGBB` for most, so a menu can show them.

[`vehicle:SetPaint(paint)`](ref:method/Vehicle:SetPaint) paints what the table names and leaves the
rest; [`vehicle:GetPaint()`](ref:method/Vehicle:GetPaint) reads it back, also after a player had the
car painted in the game.

| Field | What it colours |
| --- | --- |
| `primary`, `secondary`, `tertiary` | The body's three colours |
| `primaryFinish`, `secondaryFinish`, `tertiaryFinish` | Their finishes |
| `wheels`, `wheelFinish` | The wheels |
| `interior`, `stitching`, `roof` | Inside, its seams, and a convertible's roof |
| `windowTint` | The windows |
| `headlights`, `neonSides`, `neonFront`, `neonBack` | The lights; the headlights' names are for cars |

```lua
-- /respray <colour> <finish>: the car a player sits in, by the game's names.
Command.Register('respray', function(player, args)
    local vehicle = player and player:GetVehicle()
    if not vehicle then return end
    local known = {}
    for _, field in ipairs({ 'primary', 'primaryFinish' }) do
        for _, paint in ipairs(Vehicle.GetPaints(field)) do known[field .. paint.name] = true end
    end
    local colour, finish = args[1] or '', args[2] or 'gloss'
    if not known['primary' .. colour] or not known['primaryFinish' .. finish] then
        return player:Notify('The game has no such paint.')
    end
    vehicle:SetPaint({ primary = colour, primaryFinish = finish })
end)
```

A name the game does not have raises an error, so check what a player typed, as above. `false` takes
a paint off (`{ neonFront = false }`).

[`vehicle:SetLivery(livery, layer)`](ref:method/Vehicle:SetLivery) gives a car one of the game's
liveries, by name or hash, and `nil` takes it off. Each is made for one model: its page in the
[catalog](/catalog/vehicle_parts) lists them. A car has two layers; the names of the second have
`_lyr2_` in them. [`vehicle:GetLivery(layer)`](ref:method/Vehicle:GetLivery) reads one back.

### Upgrades and a full kit

[`Vehicle.GetUpgrades(model)`](ref:function/Vehicle.GetUpgrades) gives the performance parts a
model takes, from the server's own table of the game's vehicles: `engine`, `transmission` and
`brakes` are lists, `induction` holds two lists (`turbo` and `supercharger`) and `intakes` two
(`intakes` and `airfilter`). Each list goes from the lowest level to the highest; a model with
none gives an empty table. The levels are the game's own names (`cmn_statmod_engine1` to `4`);
what each changes in the car's handling is not measured yet.

The framework has no "full kit" of its own: a script picks the parts, so a server can sell levels
one at a time or give them all. This one gives the car a player sits in the highest level of each,
with the turbo, and keeps the parts it had:

```lua
local function best(parts, list)
    if list and #list > 0 then parts[#parts + 1] = list[#list] end
end

Command.Register('fullkit', function(player)
    if not player then return end
    local vehicle = player:GetVehicle()
    if not vehicle then return print('Not in a vehicle') end
    local upgrades = Vehicle.GetUpgrades(vehicle.Model)
    local now = vehicle:GetParts() or {}
    local parts = now.parts or {}
    best(parts, upgrades.engine)
    best(parts, upgrades.transmission)
    best(parts, upgrades.induction and upgrades.induction.turbo)
    best(parts, upgrades.intakes and upgrades.intakes.intakes)
    best(parts, upgrades.brakes)
    print(vehicle:SetParts({ preset = now.preset, parts = parts }))
end)
```

Calling it twice gives the same parts: a part named twice is fitted once. To take one level back
down, give the list again with the lower part in place of the higher one; the game takes the
higher one off.

Parts, their removal and the upgrades are built on the server and in the game client, unit-tested,
and **not tried in the game yet**; the names a preset or a part goes by depend on the game.

## Handling

[`vehicle:SetHandling(handling)`](ref:method/Vehicle:SetHandling) changes how one vehicle drives, in
percent of what its model does, for whoever drives it:

```lua
local TUNES = {
    { power = 20, topSpeed = 5 },
    { power = 40, topSpeed = 12 },
    { power = 70, topSpeed = 20 },
}

Command.Register('tune', function(player, args)
    local car = player and player:GetVehicle()
    if not car then return 'Get into a car first' end
    car:SetHandling(TUNES[args[1]])   -- none of them: as its model again
end, { params = { { name = 'level', type = 'integer' } } })
```

| Part | Limits | Meaning |
| --- | --- | --- |
| `power` | 0 to 200 | How much stronger its engine pulls. |
| `topSpeed` | -90 to 100 | How much faster or slower it can go. |
| `grip` | -100 to 100 | Below 0 the tyres hold as if wet and worn; above 0 they lose less of their grip in the rain. It never gives more grip than new tyres have on a dry road. |

- **The server keeps it** while the vehicle is in the world, and every game puts it on its copy. A new
  driver, a player who comes later or a vehicle that changes hands needs nothing of yours. Save it with
  your garage's data to give it back the next day.
- **Parts left out are the model's own**, so `car:SetHandling()` takes everything away.
  [`vehicle:GetHandling()`](ref:method/Vehicle:GetHandling) reads it.
- **The server's checks know it.** What it lets a game report of a vehicle's and its riders' movement
  grows with `topSpeed`.
- **Not there:** the brakes, the steering, the suspension and the drive's bias. This build of the game
  has nothing that changes them for one vehicle alone.

Read in the game's code and **not tried in the game yet**: how much each percent is felt.

## Gears in a player's game

No native tells the gear a car is in. Inside an [in-game function](in-game-functions.md),
[`Drivetrain.Read(vehicle)`](ref:function/Drivetrain.Read) reads its gears from the car's gearbox as
that player's game has it this frame, for a speedometer's gear display or a telemetry page. It takes
the game's handle of the vehicle, as the natives give it, and answers a table, or nil:

| Field | Meaning |
| --- | --- |
| `gear` | The gear it is in: 0 is reverse, 1 and up forward. |
| `nextGear` | The gear it is shifting into; the same as `gear` when it is not shifting. |
| `gears` | How many forward gears it has. |

This one sends the player's gear to the resource's page ten times a second while
they are in a vehicle:

```lua
local speedometer = InGameFunction(function()
    while true do
        local ped = Native.Player.PLAYER_PED_ID()
        local read
        if Native.Ped.IS_PED_IN_ANY_VEHICLE(ped, false, false, false) then
            read = Drivetrain.Read(Native.Ped.GET_VEHICLE_PED_IS_USING(ped, false))
        end
        Nui.Send(read and { gear = read.gear, nextGear = read.nextGear } or { off = true })
        Thread.Wait(100)
    end
end)

Player.OnSpawned(function(player)
    speedometer:Run(player)
end)
```

- **Cars, quad bikes and motorbikes**, the player's own or any other the game has, another player's
  included. A boat, a bicycle, an aircraft or anything without a gearbox gives nil.
- **Read only.** Nothing about the car changes, and no other player is told.
- **A few a frame.** A function reads at most 8 different vehicles a frame; the next raises "call it
  less often". The same vehicle read again in the same frame costs nothing.
- **Off on another game build.** When the game's gearbox is not the one expected, every read gives nil
  and the player's log says so once.

It does not give the engine speed: no value found in the game for it falls when the car slows. For
the speed itself, the natives give it (`GET_ENTITY_SPEED`).

New, unit-tested and **not tried in the game yet**: the gears through a drive and in reverse,
another player's car, and electric cars.

## Natives on shared vehicles

A vehicle given to a native in a player's game arrives as that game's own entity for it: see
[Natives](natives.md). The native changes that one game only. What the server keeps (position,
heading, health, the lock, seats) is changed with the methods above, so every game agrees.

The server package's example resource `valet` puts this page together: `/park` keeps a car
across restarts in the resource's storage, `/lock` locks it to its owner, and no car may be
brought in near the spawn.
