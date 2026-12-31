-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Player (3.1): a player connected to the server.
--
-- One object per player id (ids are never reused while the server runs). An object of a player
-- who left keeps its properties; its methods find nothing (1.8). What the server alone keeps
-- (spawned, team, weapon, armour, health changes) comes from primitives the server adds; without
-- them (the runtime's own tests) those read as nothing.
--
-- For the other files: api.Player(id) is the Player with this id while they are connected, or
-- nil; api.PlayerId(value) the id of a Player or of an id, or nil; api.Actor(id) a player's or an
-- entity's id into its object; api.Hitter(id) the same, a player who left a short while ago
-- included (who hit or killed); api.WeaponHash(where, index, value) a weapon argument (a name or
-- a hash) into its hash. An object's private state is
-- `{ id, name, account }`. api.Entity(id), when the entity classes set it, turns an entity's id
-- into its object (a ped that hurt a player, a vehicle that exploded).
local api, P = ...
local type, mathtype, ipairs, pairs, pcall, tostring, pi = type, math.type, ipairs, pairs, pcall,
    tostring, math.pi

local Player = api.Class('Player', { var = 'player' })

local ENTITY_BASE = 1048576

local function info(id) return P.playerInfo(id) end

local function make(id, name, account)
    return Player:New({ id = id, name = name, account = account })
end

-- The object for `id`; `name` and `account` when the player is no longer listed.
local function object(id, name, account)
    return Player:Cached(id, function()
        if name == nil then
            local found = info(id)
            if not found then return nil end
            name, account = found.name, found.account
        end
        return make(id, name, account)
    end)
end

function api.Player(id)
    if mathtype(id) ~= 'integer' then
        if type(id) ~= 'number' or id ~= math.floor(id) then return nil end
        id = math.tointeger(id)
    end
    if not id or id <= 0 or id >= ENTITY_BASE or not info(id) then return nil end
    return object(id)
end

function api.PlayerId(value)
    if api.Is(value, 'Player') then return api.Data(value).id end
    if mathtype(value) == 'integer' then return value end
    return nil
end

api.Entity = api.Entity or function() return nil end

-- A player's or an entity's id, as the server hands it, into its object (or nil).
function api.Actor(id)
    if type(id) ~= 'number' or id == 0 then return nil end
    if id >= ENTITY_BASE then return api.Entity(id) end
    return api.Player(id)
end

-- Who hit or killed, as the server hands their id: api.Actor's object, or, for a player who left
-- a short while ago and whom the server still names, that player's object (properties kept,
-- methods find nothing; the same object a resource kept). Nil for nobody.
function api.Hitter(id)
    local found = api.Actor(id)
    if found ~= nil or P.playerLeft == nil or type(id) ~= 'number' then return found end
    id = math.tointeger(id)
    if not id or id <= 0 or id >= ENTITY_BASE then return nil end
    local name, account = P.playerLeft(id)
    if name ~= nil then return object(id, name, account) end
end

-- `self`'s id, and what the server lists of them now (nil once they left).
local function now(self)
    local id = api.Data(self).id
    return id, info(id)
end

local function spawned(id)
    return P.playerSpawned ~= nil and P.playerSpawned(id) == true
end

local function out(where, ok, why)
    if not ok and why then api.Fail('%s: %s', where, why) end
    return ok
end

-- A weapon's name or its 32-bit hash, as the hash.
api.WeaponHash = api.WeaponHash or function(where, index, value)
    if type(value) == 'string' then
        if value == '' then api.Fail('%s: argument %d (weapon) must not be empty', where, index) end
        return P.hashOf(value)
    end
    value = api.Arg(where, index, value, 'integer', 'weapon')
    return value & 0xFFFFFFFF
end

-- Finding ----------------------------------------------------------------------------------------

Player:Function('Get', function(id)
    api.Arg('Player.Get', 1, id, 'integer', 'id')
    return api.Player(id)
end)

Player:Function('GetByAccount', function(account)
    api.Arg('Player.GetByAccount', 1, account, 'string', 'account')
    if account:sub(1, 8) ~= 'account:' then account = 'account:' .. account end
    for _, id in ipairs(P.playerIds()) do
        local found = info(id)
        if found and found.account == account then return object(id) end
    end
    return nil
end)

Player:Function('All', function()
    local list = {}
    for _, id in ipairs(P.playerIds()) do
        local player = object(id)
        if player then list[#list + 1] = player end
    end
    return list
end)

Player:Function('Count', function() return #P.playerIds() end)

-- Everyone connecting now (`Player.OnConnecting`), the oldest first (P.arrivals, which the
-- server adds: a list of `{ id, name, account, identifiers }`).
Player:Function('GetArrivals', function()
    local list = {}
    if not P.arrivals then return list end
    for i, state in ipairs(P.arrivals()) do list[i] = api.Arrival(state) end
    return list
end)

-- Properties -------------------------------------------------------------------------------------

Player:Property('Id', function(self) return api.Data(self).id end)
Player:Property('Name', function(self) return api.Data(self).name end)
Player:Property('Account', function(self) return api.Data(self).account end)

-- Who they are -----------------------------------------------------------------------------------

Player:Method('IsConnected', function(self)
    local _, found = now(self)
    return found ~= nil
end)

Player:Method('GetIdentifiers', function(self)
    local _, found = now(self)
    return found and found.identifiers or {}
end)

-- The round trip to their game in whole milliseconds, as the server's connection to it measures
-- it (P.playerPing, which the server adds). Reading it sends nothing.
Player:Method('GetPing', function(self)
    local id, found = now(self)
    if not found or not P.playerPing then return nil end
    return P.playerPing(id)
end)

-- Whole seconds since their game joined (P.playerTimeOnline, which the server adds); a game that
-- took its seat back after a dropped connection keeps its time.
Player:Method('GetTimeOnline', function(self)
    local id, found = now(self)
    if not found or not P.playerTimeOnline then return nil end
    return P.playerTimeOnline(id)
end)

Player:Method('IsAdmin', function(self)
    local _, found = now(self)
    return found ~= nil and found.admin == true
end)

Player:Method('IsAllowed', function(self, object)
    api.Arg('player:IsAllowed', 1, object, 'string', 'object')
    local allowed, why = P.playerAllowed(api.Data(self).id, object)
    if allowed == nil then api.Fail('player:IsAllowed: %s', why) end
    return allowed
end)

Player:Method('Kick', function(self, reason)
    reason = api.Arg('player:Kick', 1, reason, 'string?', 'reason') or ''
    if #reason > 256 then api.Fail('player:Kick: argument 1 (reason) is at most 256 bytes, not %d', #reason) end
    local id, found = now(self)
    if not found then return false end
    return out('player:Kick', P.kickPlayer(id, reason))
end)

Player:Method('RunCommand', function(self, line)
    api.Arg('player:RunCommand', 1, line, 'string', 'line')
    local id, found = now(self)
    if not found then return false end
    return out('player:RunCommand', P.playerCommand(id, line))
end)

-- In the world -----------------------------------------------------------------------------------

local MAP = 30000

local function place(where, index, value)
    local position = api.AsVector(3, where, index, api.Is(value, 'Vector4') and value:ToVector3() or value, 'position')
    for _, n in ipairs({ position.x, position.y, position.z }) do
        if n ~= n or n < -MAP or n > MAP then
            api.Fail('%s: argument %d (position) must be on the map, within %d m of its centre', where, index, MAP)
        end
    end
    return position
end

Player:Method('Spawn', function(self, position, heading)
    local h = 0.0
    if api.Is(position, 'Vector4') then h = position.w end
    position = place('player:Spawn', 1, position)
    if heading ~= nil then h = api.Arg('player:Spawn', 2, heading, 'number', 'heading') end
    if h ~= h or h == math.huge or h == -math.huge then
        api.Fail('player:Spawn: argument 2 (heading) must be a number of degrees')
    end
    local id, found = now(self)
    if not found then return false end
    local radians = (h % 360.0) * pi / 180.0
    local ok = out('player:Spawn', P.spawnPlayer(id, position.x, position.y, position.z, radians))
    if ok and P.playerOut then P.playerOut(id, true) end
    return ok
end)

Player:Method('Despawn', function(self)
    local id, found = now(self)
    if not found then return false end
    local ok = out('player:Despawn', P.despawnPlayer(id))
    if ok and P.playerOut then P.playerOut(id, false) end
    return ok
end)

Player:Method('IsSpawned', function(self)
    local id, found = now(self)
    return found ~= nil and spawned(id)
end)

Player:Method('GetSpawnState', function(self)
    local id, found = now(self)
    if not found or not P.playerSpawnState then return nil end
    return P.playerSpawnState(id)
end)

Player:Method('GetPosition', function(self)
    local _, found = now(self)
    local at = found and found.position
    if not at then return nil end
    return api.Vector(3, at[1], at[2], at[3])
end)

Player:Method('SetPosition', function(self, position)
    position = place('player:SetPosition', 1, position)
    local id, found = now(self)
    if not found then return false, 'gone' end
    if not spawned(id) then return false, 'not-spawned' end
    return out('player:SetPosition', P.teleportPlayer(id, position.x, position.y, position.z))
end)

-- Which way they face and how they move, by the pose the server last accepted from their game
-- (P.playerMotion, which the server adds: heading in degrees, then velocity x, y, z in metres a
-- second, their vehicle's while they ride one). Nil before they have a pose.
local function motion(self)
    local id, found = now(self)
    if not found or not P.playerMotion then return nil end
    return P.playerMotion(id)
end

Player:Method('GetHeading', function(self)
    return (motion(self))
end)

Player:Method('GetVelocity', function(self)
    local heading, x, y, z = motion(self)
    if heading == nil then return nil end
    return api.Vector(3, x, y, z)
end)

Player:Method('GetSpeed', function(self)
    local heading, x, y, z = motion(self)
    if heading == nil then return nil end
    return math.sqrt(x * x + y * y + z * z)
end)

-- Routing buckets: the bucket files give api.Bucket(n) (a number's Bucket), api.AsBucket(where,
-- index, value) (a Bucket or a number's number) and P.playerBucket / P.setPlayerBucket.
local function buckets(where)
    if not (api.Bucket and api.AsBucket and P.playerBucket and P.setPlayerBucket) then
        api.Fail('%s: this server has no routing buckets', where)
    end
end

Player:Method('GetBucket', function(self)
    buckets('player:GetBucket')
    local id, found = now(self)
    if not found then return nil end
    local n = P.playerBucket(id)
    return n and api.Bucket(n) or nil
end)

Player:Method('SetBucket', function(self, bucket)
    buckets('player:SetBucket')
    local n = api.AsBucket('player:SetBucket', 1, bucket)
    local id, found = now(self)
    if not found then return false, 'gone' end
    if P.setPlayerBucket(id, n) == false then return false, 'gone' end
    return true
end)

-- Sky holds: this resource's time of day and weather for one player, laid over their bucket's.
-- The server gives P.setSkyHold(id, hour, minute, weather?), P.clearSkyHold(id) and P.skyHold(id)
-- (hour, minute and weather, or nothing); without them a player holds nothing and is gone.
local SKY_HOLD_KEYS = { 'hour', 'minute', 'weather' }

-- A hold's hour, minute and weather key (nil: the bucket's), with bucket:SetTime's limits.
local function skyHold(where, hold)
    if type(hold) ~= 'table' then
        api.Fail('%s: argument 1 (hold) is a table { hour = ..., minute = ..., weather = ... } or nil, not %s',
            where, type(hold))
    end
    for key in pairs(hold) do
        if key ~= 'hour' and key ~= 'minute' and key ~= 'weather' then
            api.Unknown('A sky hold', key, SKY_HOLD_KEYS)
        end
    end
    local hour = api.Arg(where, 1, hold.hour, 'integer', 'hold.hour')
    local minute = api.Arg(where, 1, hold.minute, 'integer?', 'hold.minute') or 0
    if hour < 0 or hour > 23 then api.Fail('%s: argument 1 (hold.hour) is 0 to 23, not %d', where, hour) end
    if minute < 0 or minute > 59 then api.Fail('%s: argument 1 (hold.minute) is 0 to 59, not %d', where, minute) end
    local weather = hold.weather ~= nil and api.WeatherKey(where, 1, hold.weather, 'hold.weather') or nil
    return hour, minute, weather
end

Player:Method('SetSkyHold', function(self, hold)
    local where = 'player:SetSkyHold'
    local hour, minute, weather
    if hold ~= nil then hour, minute, weather = skyHold(where, hold) end
    local id, found = now(self)
    if not found or not P.setSkyHold then return false, 'gone' end
    local ok, why
    if hold == nil then
        ok, why = P.clearSkyHold(id)
    else
        ok, why = P.setSkyHold(id, hour, minute, weather)
    end
    if not ok and why ~= 'gone' then api.Fail('%s: %s', where, why) end
    return ok, why
end)

Player:Method('GetSkyHold', function(self)
    local id, found = now(self)
    if not found or not P.skyHold then return nil end
    local hour, minute, weather = P.skyHold(id)
    if hour == nil then return nil end
    return { hour = hour, minute = minute, weather = weather }
end)

-- Vehicles: the server's own seats. The entity files give api.EntityArg, api.Seat, api.State,
-- api.EntityOf and api.Answer; the server gives P.playerSeat(id) (a vehicle's id and the seat),
-- P.putPlayerIn(id, vehicle, seat) and P.takePlayerOut(id). Without the server a player sits in
-- nothing, and seating one raises.
local function seat(id)
    if not P.playerSeat then return nil, nil end
    return P.playerSeat(id)
end

local function vehicles(where)
    if not (P.putPlayerIn and api.EntityArg) then
        api.Fail('%s: this server has no shared vehicles', where)
    end
end

Player:Method('GetVehicle', function(self)
    local id, found = now(self)
    if not found then return nil end
    local vehicle = seat(id)
    return vehicle and api.EntityOf(vehicle) or nil
end)

Player:Method('GetSeat', function(self)
    local id, found = now(self)
    if not found then return nil end
    local _, number = seat(id)
    return number
end)

Player:Method('PutInVehicle', function(self, vehicle, number)
    local where = 'player:PutInVehicle'
    vehicles(where)
    vehicle = api.EntityArg(where, 1, vehicle, 'Vehicle', 'vehicle')
    number = api.Seat(where, 2, number, -1)
    local id, found = now(self)
    if not found or vehicle == nil or api.State(vehicle) == nil then return false, 'gone' end
    return api.Answer(where, P.putPlayerIn(id, vehicle.Id, number))
end)

Player:Method('LeaveVehicle', function(self, options)
    local where = 'player:LeaveVehicle'
    api.Arg(where, 1, options, 'table?', 'options')
    local jump = false
    for name, given in pairs(options or {}) do
        if name ~= 'jump' then api.Unknown('A leave option', name, { 'jump' }) end
        jump = api.Arg(where, 1, given, 'boolean', 'jump')
    end
    vehicles(where)
    local id, found = now(self)
    if not found then return false end
    return P.takePlayerOut(id, jump)
end)

-- Health, armour and weapon ----------------------------------------------------------------------

Player:Method('GetHealth', function(self)
    local _, found = now(self)
    return found and found.health or nil
end)

Player:Method('SetHealth', function(self, health)
    api.Arg('player:SetHealth', 1, health, 'number', 'health')
    if health ~= health or health < 0 or health == math.huge then
        api.Fail('player:SetHealth: argument 1 (health) must be 0 or more')
    end
    local id, found = now(self)
    if not found then return false, 'gone' end
    if not spawned(id) then return false, 'not-spawned' end
    if found.dead then return false, 'dead' end
    return P.setPlayerHealth(id, health + 0.0)
end)

Player:Method('IsDead', function(self)
    local _, found = now(self)
    return found ~= nil and found.dead == true
end)

local function kit(id)
    if not P.playerKit then return nil end
    return P.playerKit(id)
end

-- The armour is the server's, as the health is: the world keeps it, damage lowers it.
Player:Method('GetArmour', function(self)
    local id, found = now(self)
    if not found or not P.playerArmour then return 0 end
    local armour = P.playerArmour(id) or 0
    return math.tointeger(armour) or armour
end)

Player:Method('SetArmour', function(self, armour)
    armour = api.Arg('player:SetArmour', 1, armour, 'number', 'armour')
    if armour ~= armour or armour < 0 or armour > 100 then
        api.Fail('player:SetArmour: argument 1 (armour) must be 0 to 100, not %s', tostring(armour))
    end
    local id, found = now(self)
    if not found or not P.setPlayerArmour then return false, 'gone' end
    if found.dead then return false, 'dead' end
    return P.setPlayerArmour(id, math.floor(armour + 0.5) + 0.0)
end)

-- A list of weapon attachments (names or 32-bit hashes) as hashes; the server checks the count,
-- zeros and repeats, and its answer is raised.
local function attachmentHashes(where, index, list)
    api.Arg(where, index, list, 'table', 'attachments')
    api.WholeList(where, 'attachments', list)
    local hashes = {}
    for i, value in ipairs(list) do
        if type(value) == 'string' and value ~= '' then
            hashes[i] = P.hashOf(value)
        elseif mathtype(value) == 'integer' then
            hashes[i] = value & 0xFFFFFFFF
        else
            api.Fail('%s: argument %d (attachments) item %d must be a name or a hash', where, index, i)
        end
    end
    return hashes
end

-- The most rounds the server keeps of one kind (world/ammo).
local MAX_ROUNDS = 9999

local function roundsArg(where, index, value, name)
    value = api.Arg(where, index, value, 'integer', name)
    if value < 0 or value > MAX_ROUNDS then
        api.Fail('%s: argument %d (%s) must be 0 to %d rounds, not %d', where, index, name, MAX_ROUNDS, value)
    end
    return value
end

-- A method that changes the rounds of what a weapon takes: `change(id, weapon, rounds)`.
local function ammoMethod(name, change)
    Player:Method(name, function(self, weapon, rounds)
        local where = 'player:' .. name
        weapon = api.WeaponHash(where, 1, weapon)
        rounds = roundsArg(where, 2, rounds, 'rounds')
        local id, found = now(self)
        if not found or not P.giveAmmo then return false, 'gone' end
        if not change(id, weapon, rounds) then return false, 'gone' end
        return true
    end)
end

ammoMethod('GiveAmmo', function(id, weapon, rounds) return P.giveAmmo(id, weapon, rounds) end)
ammoMethod('RemoveAmmo', function(id, weapon, rounds) return P.giveAmmo(id, weapon, -rounds) end)
ammoMethod('SetAmmo', function(id, weapon, rounds) return P.setAmmo(id, weapon, rounds) end)

Player:Method('GetAmmo', function(self, weapon)
    weapon = api.WeaponHash('player:GetAmmo', 1, weapon)
    local id, found = now(self)
    if not found or not P.ammo then return 0 end
    return P.ammo(id, weapon) or 0
end)

Player:Method('GetAllAmmo', function(self)
    local id, found = now(self)
    local all = {}
    if not found or not P.allAmmo then return all end
    for _, held in ipairs(P.allAmmo(id)) do all[held[1]] = held[2] end
    return all
end)

-- Rounds of one ammunition type: `change = { ammo, old, new, cause }`.
local function ammoChange(id, change)
    local player = api.Player(id)
    if not player or type(change) ~= 'table' then return end
    return player, { ammo = change.ammo, old = change.old, new = change.new, cause = change.cause }
end

Player:Hook('OnAmmoChanged', { from = ammoChange })

Player:Hook('OnAmmoChanging', { asks = true, from = ammoChange })

-- Tell the referee that the server gave the player a weapon, or gives it no longer
-- (`weapons_from_game`). Without the server (the runtime's own tests) there is none to tell.
local function given(id, weapon, on)
    if P.fightRule then P.fightRule({ rule = 'given', player = id, weapon = weapon, on = on }) end
end

Player:Method('GiveWeapon', function(self, weapon, options)
    -- A weapon a resource defined (weapon.lua): the game holds its base weapon.
    local defined = api.DefinedWeapon and api.DefinedWeapon(weapon)
    weapon = defined and defined.Base or api.WeaponHash('player:GiveWeapon', 1, weapon)
    if weapon == 0 then api.Fail('player:GiveWeapon: argument 1 (weapon) must name a weapon, not 0') end
    api.Arg('player:GiveWeapon', 2, options, 'table?', 'options')
    for key in pairs(options or {}) do
        if key ~= 'attachments' and key ~= 'ammo' then
            api.Unknown('A weapon option', key, { 'attachments', 'ammo' })
        end
    end
    local rounds = options and options.ammo
    if rounds ~= nil then rounds = roundsArg('player:GiveWeapon', 2, rounds, 'options.ammo') end
    local attachments = options and options.attachments
        and attachmentHashes('player:GiveWeapon', 2, options.attachments) or {}
    local id, found = now(self)
    if not found then return false, 'gone' end
    if found.dead then return false, 'dead' end
    local problem = P.setPlayerWeapon(id, weapon, attachments)
    if problem then api.Fail('player:GiveWeapon: argument 2 (options.attachments): %s', problem) end
    given(id, weapon, true)
    -- With a number the server holds that many; without one, what the game gives it with.
    if P.giveAmmo then
        if rounds then P.giveAmmo(id, weapon, rounds) else P.expectLoad(id, weapon) end
    end
    if api.HoldWeapon then api.HoldWeapon(id, defined) end
    return true
end)

Player:Method('RemoveWeapon', function(self, weapon)
    if weapon ~= nil then
        local defined = api.DefinedWeapon and api.DefinedWeapon(weapon)
        weapon = defined and defined.Base or api.WeaponHash('player:RemoveWeapon', 1, weapon)
    end
    local id, found = now(self)
    if not found then return false end
    -- Not the kit's weapon: a second one given before, or one only their game has.
    if weapon and P.takeOtherWeapon(id, weapon) then
        given(id, weapon, false)
        return true
    end
    -- Read before the kit forgets it.
    local had = kit(id)
    P.setPlayerWeapon(id, nil, {})
    if had then given(id, had, false) end
    if api.HoldWeapon then api.HoldWeapon(id, nil) end
    return true
end)

Player:Method('SetWeaponAttachments', function(self, attachments)
    local hashes = attachmentHashes('player:SetWeaponAttachments', 1, attachments)
    local id, found = now(self)
    if not found then return false, 'gone' end
    local problem = P.setPlayerAttachments(id, hashes)
    if problem == 'unarmed' then return false, 'unarmed' end
    if problem then api.Fail('player:SetWeaponAttachments: argument 1 (attachments): %s', problem) end
    return true
end)

Player:Method('GetWeaponAttachments', function(self)
    local id, found = now(self)
    if not found or not P.playerAttachments then return {} end
    return P.playerAttachments(id)
end)

Player:Method('GetWeapon', function(self)
    local id, found = now(self)
    if not found then return nil end
    local weapon = kit(id)
    local defined = api.HeldWeapon and api.HeldWeapon(id)
    if defined and weapon == defined.Base then return defined end
    return weapon
end)

-- Money ------------------------------------------------------------------------------------------
-- The server's own, per portal account: P.money(account) an account's cash and bank (nil when
-- the server never saw it), P.playerMoney(account) a player's (the start amounts the first time),
-- P.changeMoney(account, change, purse, amount, second, player) true, or false and a reason;
-- P.moneyEnabled() false while the server keeps no money (`set money_enabled off`): every
-- change answers 'unsupported', the balances read as none.
-- Without them (the runtime's own tests) there is no money, and asking for it raises.

local MAX_MONEY = 2147483647

local function bank(where)
    if not (P.money and P.playerMoney and P.changeMoney) then
        api.Fail('%s: this server keeps no money', where)
    end
end

-- Whether the server keeps money now (`set money_enabled`).
local function kept()
    return P.moneyEnabled == nil or P.moneyEnabled()
end

-- A reason that is the database failing raises; any other is the answer.
local function answer(where, ok, why)
    if why == 'storage' then api.Fail('%s: the server\'s database failed (the server log says why)', where) end
    return ok, why
end

-- An amount of money: a whole number 0 or more, as an integer (past the limit, one more than
-- it, which the server refuses as what the change is); nil when it is not one.
local function whole(where, index, value, name)
    value = api.Arg(where, index, value, 'number', name or 'amount')
    if value ~= value or value < 0 or value ~= math.floor(value) then return nil end
    if value > MAX_MONEY then return MAX_MONEY + 1 end
    return math.tointeger(value)
end

-- A portal account as `player.Account` gives it, with or without `account:`.
local function account(where, index, value)
    api.Arg(where, index, value, 'string', 'account')
    local key = value:sub(1, 8) == 'account:' and value:sub(9) or value
    if #key < 1 or #key > 64 or key:find('[^%w_%-]') then
        api.Fail('%s: argument %d (account) must be a portal account, as player.Account gives it', where, index)
    end
    return key
end
api.AccountKey = account

local function balances(where, self)
    bank(where)
    local _, found = now(self)
    if not found or not found.account then return nil end
    local cash, money, why = P.playerMoney(found.account)
    answer(where, nil, why)
    return cash, money
end

-- Change `self`'s money: `change` of `purse` (or both, for a transfer) by `value`.
local function change(where, self, kind, purse, value)
    bank(where)
    local amount = whole(where, 1, value)
    if not kept() then return false, 'unsupported' end
    local _, found = now(self)
    if not found then return false, 'gone' end
    if not found.account then return false, 'no-account' end
    if amount == nil then return false, 'invalid' end
    return answer(where, P.changeMoney(found.account, kind, purse, amount, nil, true))
end

Player:Method('GetCash', function(self)
    local cash = balances('player:GetCash', self)
    return cash or 0
end)

Player:Method('GetBank', function(self)
    local _, money = balances('player:GetBank', self)
    return money or 0
end)

for _, purse in ipairs({ 'Cash', 'Bank' }) do
    local key = purse:lower()
    for _, kind in ipairs({ 'Set', 'Add', 'Remove' }) do
        local name = kind .. purse
        local where = 'player:' .. name
        Player:Method(name, function(self, amount)
            return change(where, self, kind:lower(), key, amount)
        end)
    end
end

Player:Method('Deposit', function(self, amount)
    return change('player:Deposit', self, 'deposit', nil, amount)
end)

Player:Method('Withdraw', function(self, amount)
    return change('player:Withdraw', self, 'withdraw', nil, amount)
end)

Player:Function('GetMoney', function(of)
    local where = 'Player.GetMoney'
    local key = account(where, 1, of)
    bank(where)
    local cash, money, why = P.money(key)
    answer(where, nil, why)
    if cash == nil then return nil end
    return { cash = cash, bank = money }
end)

Player:Function('SetMoney', function(of, cash, money)
    local where = 'Player.SetMoney'
    local key = account(where, 1, of)
    local first, second = whole(where, 2, cash, 'cash'), whole(where, 3, money, 'bank')
    bank(where)
    if not kept() then return false, 'unsupported' end
    if first == nil or second == nil then return false, 'invalid' end
    return answer(where, P.changeMoney(key, 'both', nil, first, second, false))
end)

-- Data -------------------------------------------------------------------------------------------
-- The server's own, shared by every resource: P.setPlayerData(id, key, json, persist) (json nil
-- clears the key) and P.clearPlayerData(id) true, or false and a reason; P.playerData(id, key)
-- the JSON and whether it is persisted; P.allPlayerData(id) keys to JSON, nil once they left.
-- Values cross as JSON, as Storage keeps them. Without the server there is no shared data.

local function shelf(where)
    if not (P.setPlayerData and P.playerData and P.allPlayerData and P.clearPlayerData) then
        api.Fail('%s: shared player data needs the server', where)
    end
end

Player:Method('SetData', function(self, key, value, options)
    local where = 'player:SetData'
    key = api.DataKey(where, key)
    local text = api.DataValue(where, value)
    api.Arg(where, 3, options, 'table?', 'options')
    local persist = false
    for name, given in pairs(options or {}) do
        if name ~= 'persist' then api.Unknown('A data option', name, { 'persist' }) end
        persist = api.Arg(where, 3, given, 'boolean', 'persist')
    end
    shelf(where)
    local id, found = now(self)
    if not found then return false, 'gone' end
    return answer(where, P.setPlayerData(id, key, text, persist))
end)

Player:Method('GetData', function(self, key)
    key = api.DataKey('player:GetData', key)
    shelf('player:GetData')
    return api.DataDecoded((P.playerData(api.Data(self).id, key)))
end)

Player:Method('GetAllData', function(self)
    shelf('player:GetAllData')
    local all = {}
    for key, text in pairs(P.allPlayerData(api.Data(self).id) or {}) do
        all[key] = api.DataDecoded(text)
    end
    return all
end)

Player:Method('ClearData', function(self, key)
    local where = 'player:ClearData'
    if key ~= nil then key = api.DataKey(where, key) end
    shelf(where)
    local id, found = now(self)
    if not found then return false, 'gone' end
    if key == nil then return answer(where, P.clearPlayerData(id)) end
    return answer(where, P.setPlayerData(id, key, nil, false))
end)

Player:Method('IsDataPersisted', function(self, key)
    key = api.DataKey('player:IsDataPersisted', key)
    shelf('player:IsDataPersisted')
    local _, persisted = P.playerData(api.Data(self).id, key)
    return persisted == true
end)

-- Attribute ranks -------------------------------------------------------------------------------
-- The server's own, kept per portal account on this server: P.playerAttributeRank(id, attribute)
-- the kept rank or nil; P.setPlayerAttributeRank(id, attribute, rank) (rank nil: the game's own
-- again) true, or false and a reason. Without the server there are no kept ranks.

-- The game's attributes are numbered 0 to ATTRIBUTES - 1, ranks 0 to MAX_RANK (romevi_session's
-- order::ATTRIBUTES and MAX_ATTRIBUTE_RANK).
local ATTRIBUTES, MAX_RANK = 41, 100

local function ranks(where)
    if not (P.playerAttributeRank and P.setPlayerAttributeRank) then
        api.Fail('%s: attribute ranks need the server', where)
    end
end

-- A whole number from 0 to `most`, as an integer; raises naming the argument otherwise.
local function upTo(where, index, value, name, most)
    value = api.Arg(where, index, value, 'number', name)
    if value ~= value or value < 0 or value > most or value ~= math.floor(value) then
        api.Fail('%s: argument %d (%s) must be a whole number from 0 to %d, not %s', where, index,
            name, most, tostring(value))
    end
    return math.tointeger(value)
end

Player:Method('GetAttributeRank', function(self, attribute)
    local where = 'player:GetAttributeRank'
    attribute = upTo(where, 1, attribute, 'attribute', ATTRIBUTES - 1)
    ranks(where)
    return P.playerAttributeRank(api.Data(self).id, attribute)
end)

Player:Method('SetAttributeRank', function(self, attribute, rank)
    local where = 'player:SetAttributeRank'
    attribute = upTo(where, 1, attribute, 'attribute', ATTRIBUTES - 1)
    rank = upTo(where, 2, rank, 'rank', MAX_RANK)
    ranks(where)
    local id, found = now(self)
    if not found then return false, 'gone' end
    return answer(where, P.setPlayerAttributeRank(id, attribute, rank))
end)

Player:Method('ClearAttributeRank', function(self, attribute)
    local where = 'player:ClearAttributeRank'
    attribute = upTo(where, 1, attribute, 'attribute', ATTRIBUTES - 1)
    ranks(where)
    local id, found = now(self)
    if not found then return false, 'gone' end
    return answer(where, P.setPlayerAttributeRank(id, attribute, nil))
end)

-- Fights -----------------------------------------------------------------------------------------

Player:Method('SetTeam', function(self, team)
    api.Arg('player:SetTeam', 1, team, 'string?', 'team')
    if team ~= nil and (#team < 1 or #team > 64) then
        api.Fail('player:SetTeam: argument 1 (team) is 1 to 64 bytes, not %d', #team)
    end
    local id, found = now(self)
    if not found then return false end
    local ok = out('player:SetTeam', P.fightRule({ rule = 'team', player = id, team = team }))
    if ok and P.setPlayerTeam then P.setPlayerTeam(id, team) end
    return ok
end)

-- A game model's screen the player uses, `{ resource, model, position }`, from its parts.
local function screenOf(resource, model, x, y, z)
    if resource == nil then return nil end
    return { resource = resource, model = model, position = api.Vector(3, x, y, z) }
end

Player:Method('GetModelScreen', function(self)
    local id, found = now(self)
    if not found or not P.modelScreen then return nil end
    return screenOf(P.modelScreen(id))
end)

Player:Method('GetTeam', function(self)
    local id, found = now(self)
    if not found or not P.playerTeam then return nil end
    return P.playerTeam(id)
end)

-- The other player of `player:SetCollidesWith` and `HasCollisionWith`: their id, and whether
-- they are still here.
local function otherOf(where, other)
    local id = api.PlayerId(other)
    if not id or id <= 0 then
        api.Fail('%s: argument 1 (other) must be a Player or a player\'s id', where)
    end
    return id, info(id) ~= nil
end

Player:Method('SetCollidesWith', function(self, other, collides)
    local where = 'player:SetCollidesWith'
    local otherId, otherHere = otherOf(where, other)
    api.Arg(where, 2, collides, 'boolean', 'collides')
    local id, found = now(self)
    if otherId == id then api.Fail('%s: a player always collides with themselves', where) end
    if not found or not otherHere then return false end
    local ok, why = P.setCollidesWith(id, otherId, collides)
    if why == 'limit' then
        api.Fail('%s: the server holds as many passing pairs as it can; let some go first', where)
    end
    return ok
end)

Player:Method('HasCollisionWith', function(self, other)
    local otherId = otherOf('player:HasCollisionWith', other)
    return P.collidesWith(api.Data(self).id, otherId)
end)

Player:Method('SetCollidesWithPlayers', function(self, collides)
    api.Arg('player:SetCollidesWithPlayers', 1, collides, 'boolean', 'collides')
    local id, found = now(self)
    if not found then return false end
    P.setCollidesWithPlayers(id, collides)
    return true
end)

Player:Method('HasCollisionWithPlayers', function(self)
    return P.collidesWithPlayers(api.Data(self).id)
end)

-- Carrying -------------------------------------------------------------------------------------

Player:Method('Carry', function(self, other)
    local where = 'player:Carry'
    local otherId = api.PlayerId(other)
    if not otherId or otherId <= 0 then
        api.Fail('%s: argument 1 (player) must be a Player or a player\'s id', where)
    end
    local id, found = now(self)
    if otherId == id then api.Fail('%s: a player cannot carry themselves', where) end
    if not found or not info(otherId) or not P.carryPlayer then return false, 'gone' end
    local ok, why = P.carryPlayer(id, otherId)
    if ok then return true end
    return false, why
end)

Player:Method('Drop', function(self)
    local id, found = now(self)
    if not found or not P.dropCarry then return false end
    return P.dropCarry(id)
end)

-- The carry the player is in: their id, the carrier's and the carried player's.
local function carryOf(self)
    local id, found = now(self)
    if not found or not P.playerCarry then return id end
    return id, P.playerCarry(id)
end

Player:Method('GetCarrier', function(self)
    local id, carrier = carryOf(self)
    if carrier == nil or carrier == id then return nil end
    return api.Player(carrier)
end)

Player:Method('GetCarried', function(self)
    local id, carrier, carried = carryOf(self)
    if carrier ~= id or carried == nil then return nil end
    return api.Player(carried)
end)

-- Spectating: the server gives P.spectate(id, feed), P.stopSpectating(id) and
-- P.playerSpectating(id) (`resources/api/player/spectate.rs`). A feed is a place (with what it
-- looks at), another Player or a shared entity.
local function spectating(where)
    if not (P.spectate and P.stopSpectating and P.playerSpectating) then
        api.Fail('%s: this server has no spectating', where)
    end
end

local function feedOf(where, id, target, look)
    if api.Is(target, 'Player') then
        if look ~= nil then api.Fail('%s: argument 2 (look) is only for a position', where) end
        local other = api.Data(target).id
        if other == id then api.Fail('%s: a player cannot spectate themselves', where) end
        return { player = other }
    end
    if api.Is(target, 'Entity') then
        if look ~= nil then api.Fail('%s: argument 2 (look) is only for a position', where) end
        return { entity = target.Id }
    end
    if not (api.Is(target, 'Vector3') or api.Is(target, 'Vector4')) then
        api.Fail('%s: argument 1 (target) must be a Player, an entity or a position', where)
    end
    local at = place(where, 1, target)
    local feed = { point = { at.x, at.y, at.z } }
    if look ~= nil then
        local towards = place(where, 2, look)
        feed.look = { towards.x, towards.y, towards.z }
    end
    return feed
end

Player:Method('Spectate', function(self, target, look)
    local where = 'player:Spectate'
    spectating(where)
    local id, found = now(self)
    local feed = feedOf(where, id, target, look)
    if not found then return false, 'gone' end
    return P.spectate(id, feed)
end)

Player:Method('StopSpectating', function(self)
    spectating('player:StopSpectating')
    local id, found = now(self)
    if not found then return false, 'gone' end
    return P.stopSpectating(id)
end)

Player:Method('IsSpectating', function(self)
    local id, found = now(self)
    return found ~= nil and P.playerSpectating ~= nil and P.playerSpectating(id) == true
end)

Player:Method('SetOnFire', function(self, owner)
    local blamed
    if owner ~= nil then
        blamed = api.PlayerId(owner)
        if not blamed or blamed <= 0 then
            api.Fail('player:SetOnFire: argument 1 (owner) must be a Player or a player\'s id, or nil')
        end
    end
    local id, found = now(self)
    if not found then return false, 'gone' end
    if not spawned(id) then return false, 'not-spawned' end
    if found.dead then return false, 'dead' end
    return out('player:SetOnFire', P.blastOrder({ blast = 'ignite', at = { 0, 0, 0 }, owner = blamed, player = id }))
end)

-- Invincible and frozen: one value per player that the server keeps with the seat and their game
-- applies (P.setPlayerCondition(id, word, on), P.playerCondition(id, word); words 'invincible'
-- and 'frozen'). Without the server's primitives a player reads as neither and is gone.
local function setCondition(where, self, word, on)
    api.Arg(where, 1, on, 'boolean', 'on')
    local id, found = now(self)
    if not found or not P.setPlayerCondition then return false, 'gone' end
    return P.setPlayerCondition(id, word, on)
end

local function condition(self, word)
    local id, found = now(self)
    return found ~= nil and P.playerCondition ~= nil and P.playerCondition(id, word) == true
end

Player:Method('SetInvincible', function(self, on)
    return setCondition('player:SetInvincible', self, 'invincible', on)
end)

Player:Method('IsInvincible', function(self) return condition(self, 'invincible') end)

Player:Method('SetFrozen', function(self, on)
    return setCondition('player:SetFrozen', self, 'frozen', on)
end)

Player:Method('IsFrozen', function(self) return condition(self, 'frozen') end)

-- Attaching: the server keeps who is fastened to what and tells every game
-- (P.attachPlayer(id, target, bone, ox, oy, oz, rx, ry, rz, collision) -> ok, why;
-- P.detachPlayer(id) -> boolean; P.playerAttachedTo(id) -> target, bone, ox, oy, oz, rx, ry, rz,
-- collision; P.playersAttachedTo(target) -> ids). A bone's name is sent as its hash (Hash.Of).
local MAX_BONE = 0xFFFFFFFF

local function attachTarget(where, value)
    if api.Is(value, 'Player') then return value.Id end
    if api.Is(value, 'Entity') then return api.Data(value).id end
    if type(value) == 'table' then
        api.Fail('%s: argument 1 (target) must be a Player, a Ped, a Vehicle or an Object, or its id', where)
    end
    return api.Arg(where, 1, value, 'integer', 'target')
end

local function bone(where, value)
    if value == nil then return 0 end
    if type(value) == 'string' then
        if value == '' then api.Fail('%s: options.bone must not be empty', where) end
        return P.hashOf(value)
    end
    if mathtype(value) ~= 'integer' or value < 0 or value > MAX_BONE then
        api.Fail('%s: options.bone must be a bone\'s name or its tag (0 to %d), not %s', where, MAX_BONE,
            tostring(value))
    end
    return value
end

local function attachOptions(where, options)
    if options == nil then return 0, api.Vector(3, 0, 0, 0), api.Vector(3, 0, 0, 0), false end
    api.Arg(where, 2, options, 'table', 'options')
    local offset = options.offset == nil and api.Vector(3, 0, 0, 0)
        or api.AsVector(3, where, 2, options.offset, 'options.offset')
    local rotation = options.rotation == nil and api.Vector(3, 0, 0, 0)
        or api.AsVector(3, where, 2, options.rotation, 'options.rotation')
    local collision = options.collision
    if collision ~= nil and type(collision) ~= 'boolean' then
        api.Fail('%s: options.collision must be a boolean, not %s', where, type(collision))
    end
    return bone(where, options.bone), offset, rotation, collision == true
end

-- The same checks for what else is fastened (attach.lua).
api.AttachTarget, api.AttachOptions = attachTarget, attachOptions

-- What a fastening's parts are for a script: the target and how; nil for none.
function api.Attachment(target, at, ox, oy, oz, rx, ry, rz, collision)
    if target == nil then return nil end
    return api.Occupant(target), {
        bone = at ~= 0 and at or nil,
        offset = api.Vector(3, ox, oy, oz),
        rotation = api.Vector(3, rx, ry, rz),
        collision = collision == true,
    }
end

Player:Method('AttachTo', function(self, target, options)
    local where = 'player:AttachTo'
    local to = attachTarget(where, target)
    local at, offset, rotation, collision = attachOptions(where, options)
    local id, found = now(self)
    if not found or not P.attachPlayer then return false, 'gone' end
    local ok, why = P.attachPlayer(id, to, at, offset.x, offset.y, offset.z, rotation.x, rotation.y,
        rotation.z, collision)
    if ok then return true end
    return false, why
end)

Player:Method('Detach', function(self)
    local id, found = now(self)
    if not found or not P.detachPlayer then return false end
    return P.detachPlayer(id) == true
end)

Player:Method('GetAttachedTo', function(self)
    local id, found = now(self)
    if not found or not P.playerAttachedTo then return nil end
    return api.Attachment(P.playerAttachedTo(id))
end)

-- Ids from here up are entities'.
local FIRST_ENTITY = 1048576

Player:Method('GetAttached', function(self)
    local id, found = now(self)
    local list = {}
    if not found or not P.playersAttachedTo then return list end
    for _, attached in ipairs(P.playersAttachedTo(id)) do
        local player = attached < FIRST_ENTITY and api.Player(attached)
        if player then list[#list + 1] = player end
    end
    return list
end)

-- Aiming: what the server keeps of their last sample (P.playerAim(id) -> aiming, x, y, z) and
-- the shared thing their game said they aim at (P.playerAimTarget(id) -> id).
Player:Method('IsAiming', function(self)
    local id, found = now(self)
    return found ~= nil and P.playerAim ~= nil and P.playerAim(id) == true
end)

Player:Method('GetAimPosition', function(self)
    local id, found = now(self)
    if not found or not P.playerAim then return nil end
    local _, x, y, z = P.playerAim(id)
    if x == nil then return nil end
    return api.Vector(3, x, y, z)
end)

Player:Method('GetAimTarget', function(self)
    local id, found = now(self)
    if not found or not P.playerAimTarget then return nil end
    return api.Occupant(P.playerAimTarget(id))
end)

-- The weapon in their hand as their game last reported it (P.playerHeldWeapon(id) -> hash).
Player:Method('GetHeldWeapon', function(self)
    local id, found = now(self)
    if not found or not P.playerHeldWeapon then return nil end
    return P.playerHeldWeapon(id)
end)

-- Game systems: the server gives P.setGameSystem(id, name, on), P.gameSystem(id, name) and
-- P.gameSystems(id). A name that is no place type and no game system is a mistake in the script.
local function gameSystems(where)
    if not (P.setGameSystem and P.gameSystem and P.gameSystems) then
        api.Fail('%s: this server has no game systems', where)
    end
end

local function unknownSystem(where, name, closest)
    api.Fail("%s: argument 1 (name) '%s' is no game system or place type (did you mean '%s'?)",
        where, name, closest)
end

Player:Method('SetGameSystem', function(self, name, enabled)
    local where = 'player:SetGameSystem'
    gameSystems(where)
    api.Arg(where, 1, name, 'string', 'name')
    api.Arg(where, 2, enabled, 'boolean?', 'enabled')
    local _, closest = P.gameSystem(0, name)
    if closest then unknownSystem(where, name, closest) end
    local id, found = now(self)
    if not found then return false, 'gone' end
    local ok, why = P.setGameSystem(id, name, enabled)
    if ok then return true end
    return false, why
end)

Player:Method('IsGameSystemEnabled', function(self, name)
    local where = 'player:IsGameSystemEnabled'
    gameSystems(where)
    api.Arg(where, 1, name, 'string', 'name')
    local id, found = now(self)
    local on, closest = P.gameSystem(id, name)
    if closest then unknownSystem(where, name, closest) end
    return found ~= nil and on == true
end)

Player:Method('GetGameSystems', function(self)
    gameSystems('player:GetGameSystems')
    local id, found = now(self)
    if not found then return nil end
    return P.gameSystems(id)
end)

-- Unlocks: one item for this player, over the switch of its kind (unlock_weapons, ...). The
-- server gives P.setUnlock(id, item, unlocked), P.unlocked(id, item) and P.unlocks(id).
local function unlocks(where)
    if not P.setUnlock then api.Fail('%s: this server has no unlocks', where) end
end

-- An item's name or its 32-bit hash, as the hash.
local function itemOf(where, value)
    if type(value) == 'string' then
        if value == '' then api.Fail('%s: argument 1 (item) must not be empty', where) end
        return P.hashOf(value)
    end
    return api.Arg(where, 1, value, 'integer', 'item') & 0xFFFFFFFF
end

Player:Method('SetUnlock', function(self, item, unlocked)
    local where = 'player:SetUnlock'
    unlocks(where)
    item = itemOf(where, item)
    api.Arg(where, 2, unlocked, 'boolean?', 'unlocked')
    local id, found = now(self)
    if not found then return false, 'gone' end
    local ok, why = P.setUnlock(id, item, unlocked)
    if ok then return true end
    return false, why
end)

Player:Method('IsUnlocked', function(self, item)
    local where = 'player:IsUnlocked'
    unlocks(where)
    item = itemOf(where, item)
    local id, found = now(self)
    return found ~= nil and P.unlocked(id, item) == true
end)

Player:Method('GetUnlocks', function(self)
    unlocks('player:GetUnlocks')
    local id, found = now(self)
    if not found then return nil end
    return P.unlocks(id)
end)

-- Skins ------------------------------------------------------------------------------------------
-- Who the player is drawn as: a skin is { model = a model's name or 64-bit key, pieces = { the
-- 32-bit hashes (or names) of pieces of that model's own wardrobe }, variants = { [piece] = the
-- 32-bit colour key of a piece not worn in its normal colour }, height = centimetres }. The server
-- orders the
-- player's game (P.setPlayerLook, P.clearPlayerLook, P.previewPlayerLook give the order's token)
-- and the game's answer settles the promise through the internal hook `romevi:lookMade`.

local lookWaiting = {}   -- token -> promise, this resource's
local lookListening = false

local function lookSettled(token, made, missing, why, replaced, heightless)
    local promise = lookWaiting[token]
    if promise == nil then return end
    lookWaiting[token] = nil
    if why then
        -- A player who left is no error of the script's.
        if why == 'gone' then api.Data(promise).handled = true end
        api.Reject(promise, why)
    else
        api.Resolve(promise, { made = made, missing = missing or {}, replaced = replaced == true,
            reason = heightless and 'unsupported' or nil })
    end
end

local function lookPromise(where, token)
    if not lookListening then
        lookListening = true
        api.Listen('romevi:lookMade', lookSettled, where)
    end
    local promise = api.NewPromise()
    lookWaiting[token] = promise
    return promise
end

local function gone()
    local promise = api.NewPromise()
    api.Data(promise).handled = true
    api.Reject(promise, 'gone')
    return promise
end

local function looks(where)
    if not P.setPlayerLook then api.Fail('%s: this server keeps no skins', where) end
end

Player:Method('SetSkin', function(self, look)
    local where = 'player:SetSkin'
    looks(where)
    local model, pieces, colours, height = api.Skin(where, 1, look)
    local id, found = now(self)
    if not found then return gone() end
    local token, why = P.setPlayerLook(id, model, pieces, colours, height)
    if not token then api.Fail('%s: %s', where, why) end
    return lookPromise(where, token)
end)

Player:Method('GetSkin', function(self)
    local id, found = now(self)
    if not found or not P.playerLook then return nil end
    local model, pieces, colours, height = P.playerLook(id)
    if model == nil then return nil end
    return api.SkinOf(model, pieces, colours, height)
end)

Player:Method('ClearSkin', function(self)
    local where = 'player:ClearSkin'
    looks(where)
    local id, found = now(self)
    if not found then return gone() end
    return lookPromise(where, P.clearPlayerLook(id))
end)

Player:Method('PreviewSkin', function(self, look, position, heading)
    local where = 'player:PreviewSkin'
    looks(where)
    local model, pieces, colours, height = 0, {}, {}, 0
    if look ~= nil then model, pieces, colours, height = api.Skin(where, 1, look) end
    local h = 0.0
    if api.Is(position, 'Vector4') then h = position.w end
    if heading ~= nil then h = api.Arg(where, 3, heading, 'number', 'heading') end
    if h ~= h or h == math.huge or h == -math.huge then
        api.Fail('%s: argument 3 (heading) must be a number of degrees', where)
    end
    local id, found = now(self)
    if not found then return gone() end
    local at
    if position ~= nil then
        at = place(where, 2, position)
    elseif look == nil then
        -- Removing the person needs no place.
        at = api.Vector(3, 0.0, 0.0, 0.0)
    elseif found.position then
        at = api.Vector(3, found.position[1], found.position[2], found.position[3])
    else
        api.Fail('%s: argument 2 (position) is needed: the player has no position yet', where)
    end
    local radians = (h % 360.0) * pi / 180.0
    local token, why = P.previewPlayerLook(id, model, pieces, colours, height, at.x, at.y, at.z,
        radians)
    if not token then api.Fail('%s: %s', where, why) end
    return lookPromise(where, token)
end)

Player:Method('SetSpawnHold', function(self, held)
    api.Arg('player:SetSpawnHold', 1, held, 'boolean', 'held')
    local id, found = now(self)
    if not found or not P.setSpawnHold then return false end
    P.setSpawnHold(id, held)
    return true
end)

-- Hooks ------------------------------------------------------------------------------------------


Player:Hook('OnJoining', { from = function(id)
    local player = api.Player(id)
    if player then return player end
end })

Player:Hook('OnLeft', { from = function(id, reason, name, account)
    return object(id, name, account), reason
end })

Player:Hook('OnSpawned', { from = function(id)
    local player = api.Player(id)
    if player then return player end
end })

Player:Hook('OnDamaged', { asks = true, from = function(id, hit)
    local player = api.Player(id)
    if not player or type(hit) ~= 'table' then return end
    return player, {
        attacker = api.Hitter(hit.attacker),
        weapon = hit.weapon,
        damage = hit.damage,
        health = hit.health,
        armourDamage = hit.armourDamage or 0,
        armour = hit.armour or 0,
        bone = hit.bone or 0,
        part = hit.part,
        cause = hit.cause,
    }
end })

Player:Hook('OnDetached', { from = function(id, target, reason)
    local player = api.Player(id)
    if not player then return end
    return player, target ~= nil and api.Occupant(target) or nil, reason
end })

-- A shot of theirs as the server took it: `shot = { weapon, origin, direction, target, position,
-- bone, part }`, before it is judged.
local function vector(value)
    if type(value) ~= 'table' then return nil end
    return api.Vector(3, value[1], value[2], value[3])
end

Player:Hook('OnShot', { from = function(id, shot)
    local player = api.Player(id)
    if not player or type(shot) ~= 'table' then return end
    return player, {
        weapon = shot.weapon or 0,
        origin = vector(shot.origin),
        direction = vector(shot.direction),
        hit = shot.hit == true,
        target = api.Actor(shot.target),
        position = vector(shot.position),
        bone = shot.bone or 0,
        part = shot.part,
    }
end })

Player:Hook('OnAimingAt', { from = function(id, target, previous)
    local player = api.Player(id)
    if not player then return end
    return player, api.Occupant(target), api.Occupant(previous)
end })

Player:Hook('OnHeldWeaponChanged', { from = function(id, weapon, previous)
    local player = api.Player(id)
    if not player then return end
    return player, weapon, previous
end })

Player:Hook('OnDied', { from = function(id, death)
    local player = api.Player(id)
    if not player or type(death) ~= 'table' then return end
    return player, {
        killer = api.Hitter(death.killer),
        weapon = death.weapon or 0,
        bone = death.bone or 0,
        part = death.part,
    }
end })

Player:Hook('OnCarried', { from = function(carrier, carried)
    local one, other = api.Player(carrier), api.Player(carried)
    if one and other then return one, other end
end })

-- One side of a carry that ended, `{ id, name, account }`: their object, also once they left.
local function side(party)
    if type(party) ~= 'table' or mathtype(party.id) ~= 'integer' then return nil end
    return object(party.id, party.name, party.account)
end

Player:Hook('OnCarryEnded', { from = function(carrier, carried, reason)
    local one, other = side(carrier), side(carried)
    if one and other then return one, other, reason end
end })

-- A balance of the player's account: `change = { account, old, new, cause, event }`, `account`
-- 'cash' or 'bank', `event` the street event the cash is from (worldevent.lua).
local function moneyChange(id, change)
    local player = api.Player(id)
    if not player or type(change) ~= 'table' then return end
    return player, {
        account = change.account, old = change.old, new = change.new, cause = change.cause,
        event = change.event and api.WorldEvent(change.event) or nil,
    }
end

Player:Hook('OnMoneyChanged', { from = moneyChange })

-- A screen as the hooks give it: `{ resource, model, position = { x, y, z } }`.
local function usedScreen(id, screen)
    -- One who left with it open is named to OnModelScreenClosed too.
    local player = api.Hitter(id)
    if not player or type(screen) ~= 'table' or type(screen.position) ~= 'table' then return end
    local at = screen.position
    return player, screenOf(screen.resource, screen.model, at[1], at[2], at[3])
end

Player:Hook('OnModelScreenOpened', { from = usedScreen })

Player:Hook('OnModelScreenClosed', { from = usedScreen })

Player:Hook('OnMoneyChanging', { asks = true, from = moneyChange })

-- One key of the player's shared data: `change = { key, value, old, persisted, resource }`.
Player:Hook('OnDataChanged', { from = function(id, change)
    local player = api.Player(id)
    if not player or type(change) ~= 'table' then return end
    return player, {
        key = change.key, value = change.value, old = change.old,
        persisted = change.persisted == true, resource = change.resource,
    }
end })

-- A player connecting, before their seat: `arrival = { id, name, account, identifiers }`.
Player:Hook('OnConnecting', { asks = true, from = function(arrival)
    if type(arrival) ~= 'table' then return end
    return api.Arrival(arrival)
end })

-- How their wait ended: `outcome` 'joined' (with the player they became), 'refused' or 'left'.
Player:Hook('OnConnectingEnded', { from = function(arrival, outcome)
    if type(arrival) ~= 'table' then return end
    return api.Arrival(arrival), outcome
end })

Player:ToString(function(self)
    local state = api.Data(self)
    return ('Player %d (%s)'):format(state.id, state.name)
end)

-- Crossing to another resource: by its id; a player who left arrives as that resource's object
-- for them, with the same name and account.
Player:Transfer(function(player)
    local state = api.Data(player)
    return { id = state.id, name = state.name, account = state.account }
end, function(state)
    return object(state.id, state.name, state.account)
end)
