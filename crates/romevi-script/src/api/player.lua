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
-- entity's id into its object; api.WeaponHash(where, index, value) a weapon argument (a name or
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
    if ok and P.playerOut then P.playerOut(id) end
    return ok
end)

Player:Method('Despawn', function(self)
    local id, found = now(self)
    if not found then return false end
    local ok = out('player:Despawn', P.despawnPlayer(id))
    if ok and P.playerOut then P.playerOut(id) end
    return ok
end)

Player:Method('IsSpawned', function(self)
    local id, found = now(self)
    return found ~= nil and spawned(id)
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

Player:Method('LeaveVehicle', function(self)
    vehicles('player:LeaveVehicle')
    local id, found = now(self)
    if not found then return false end
    return P.takePlayerOut(id)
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
    if not P.playerKit then return nil, 0 end
    return P.playerKit(id)
end

Player:Method('GetArmour', function(self)
    local id, found = now(self)
    if not found then return 0 end
    local _, armour = kit(id)
    return armour
end)

Player:Method('SetArmour', function(self, armour)
    armour = api.Arg('player:SetArmour', 1, armour, 'number', 'armour')
    if armour ~= armour or armour < 0 or armour > 100 then
        api.Fail('player:SetArmour: argument 1 (armour) must be 0 to 100, not %s', tostring(armour))
    end
    local id, found = now(self)
    if not found then return false, 'gone' end
    if found.dead then return false, 'dead' end
    P.setPlayerArmour(id, math.floor(armour + 0.5))
    return true
end)

Player:Method('GiveWeapon', function(self, weapon)
    weapon = api.WeaponHash('player:GiveWeapon', 1, weapon)
    if weapon == 0 then api.Fail('player:GiveWeapon: argument 1 (weapon) must name a weapon, not 0') end
    local id, found = now(self)
    if not found then return false, 'gone' end
    if found.dead then return false, 'dead' end
    P.setPlayerWeapon(id, weapon)
    return true
end)

Player:Method('RemoveWeapon', function(self)
    local id, found = now(self)
    if not found then return false end
    P.setPlayerWeapon(id, nil)
    return true
end)

Player:Method('GetWeapon', function(self)
    local id, found = now(self)
    if not found then return nil end
    return (kit(id))
end)

-- Money ------------------------------------------------------------------------------------------
-- The server's own, per portal account: P.money(account) an account's cash and bank (nil when
-- the server never saw it), P.playerMoney(account) a player's (the start amounts the first time),
-- P.changeMoney(account, change, purse, amount, second, player) true, or false and a reason.
-- Without them (the runtime's own tests) there is no money, and asking for it raises.

local MAX_MONEY = 2147483647

local function bank(where)
    if not (P.money and P.playerMoney and P.changeMoney) then
        api.Fail('%s: this server keeps no money', where)
    end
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
    if first == nil or second == nil then return false, 'invalid' end
    return answer(where, P.changeMoney(key, 'both', nil, first, second, false))
end)

-- Data -------------------------------------------------------------------------------------------
-- The server's own, shared by every resource: P.setPlayerData(id, key, json, persist) (json nil
-- clears the key) and P.clearPlayerData(id) true, or false and a reason; P.playerData(id, key)
-- the JSON and whether it is persisted; P.allPlayerData(id) keys to JSON, nil once they left.
-- Values cross as JSON, as Storage keeps them. Without the server there is no shared data.

local MAX_DATA_KEY, MAX_DATA_VALUE = 64, 65536
local Json = api.Public('Json')

local function shelf(where)
    if not (P.setPlayerData and P.playerData and P.allPlayerData and P.clearPlayerData) then
        api.Fail('%s: shared player data needs the server', where)
    end
end

local function dataKey(where, value)
    api.Arg(where, 1, value, 'string', 'key')
    if #value < 1 or #value > MAX_DATA_KEY then
        api.Fail('%s: argument 1 (key) must be 1 to %d bytes, not %d', where, MAX_DATA_KEY, #value)
    end
    return value
end

-- `value` as JSON, at most MAX_DATA_VALUE bytes; nil stays nil.
local function dataValue(where, value)
    if value == nil then return nil end
    local ok, text = pcall(Json.Encode, value)
    if not ok then
        api.Fail('%s: argument 2 (value) %s', where, (tostring(text):gsub('^.-Json%.Encode: ', '')))
    end
    if #text > MAX_DATA_VALUE then
        api.Fail('%s: argument 2 (value) is %d bytes as JSON; at most %d', where, #text, MAX_DATA_VALUE)
    end
    return text
end

local function decoded(text)
    if text == nil then return nil end
    return Json.Decode(text)
end

Player:Method('SetData', function(self, key, value, options)
    local where = 'player:SetData'
    key = dataKey(where, key)
    local text = dataValue(where, value)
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
    key = dataKey('player:GetData', key)
    shelf('player:GetData')
    return decoded((P.playerData(api.Data(self).id, key)))
end)

Player:Method('GetAllData', function(self)
    shelf('player:GetAllData')
    local all = {}
    for key, text in pairs(P.allPlayerData(api.Data(self).id) or {}) do
        all[key] = decoded(text)
    end
    return all
end)

Player:Method('ClearData', function(self, key)
    local where = 'player:ClearData'
    if key ~= nil then key = dataKey(where, key) end
    shelf(where)
    local id, found = now(self)
    if not found then return false, 'gone' end
    if key == nil then return answer(where, P.clearPlayerData(id)) end
    return answer(where, P.setPlayerData(id, key, nil, false))
end)

Player:Method('IsDataPersisted', function(self, key)
    key = dataKey('player:IsDataPersisted', key)
    shelf('player:IsDataPersisted')
    local _, persisted = P.playerData(api.Data(self).id, key)
    return persisted == true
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

Player:Method('GetTeam', function(self)
    local id, found = now(self)
    if not found or not P.playerTeam then return nil end
    return P.playerTeam(id)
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

Player:Hook('OnDamaged', { from = function(id, hit)
    local player = api.Player(id)
    if not player or type(hit) ~= 'table' then return end
    return player, {
        attacker = api.Actor(hit.attacker),
        weapon = hit.weapon,
        damage = hit.damage,
        health = hit.health,
        bone = hit.bone or 0,
        part = hit.part,
        cause = hit.cause,
    }
end })

Player:Hook('OnDied', { from = function(id, death)
    local player = api.Player(id)
    if not player or type(death) ~= 'table' then return end
    return player, {
        killer = api.Actor(death.killer),
        weapon = death.weapon or 0,
        bone = death.bone or 0,
        part = death.part,
    }
end })

-- A balance of the player's account: `change = { account, old, new, cause }`, `account` 'cash'
-- or 'bank'.
local function moneyChange(id, change)
    local player = api.Player(id)
    if not player or type(change) ~= 'table' then return end
    return player, { account = change.account, old = change.old, new = change.new, cause = change.cause }
end

Player:Hook('OnMoneyChanged', { from = moneyChange })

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
