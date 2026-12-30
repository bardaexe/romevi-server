-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Ped (3.4): a shared ped the server keeps (its health, armour, weapon and task), an Entity.
-- Orders are carried out by the game of the player who simulates it. Its helpers are in
-- entity.lua.
local api = ...
local type, mathtype = type, math.type

local Ped = api.Class('Ped', { var = 'ped', extends = 'Entity' })
api.EntityClass(Ped)
local E = api.Entities

Ped:Function('Create', function(model, position, heading)
    local where = 'Ped.Create'
    model = api.Model(where, 1, model)
    local x, y, z, w = api.Position(where, 2, position)
    heading = api.Arg(where, 3, heading, 'number?', 'heading') or w
    return api.CreateEntity(where, 'ped', model, x, y, z, heading)
end)

Ped:Function('CreateInVehicle', function(model, vehicle, seat)
    local where = 'Ped.CreateInVehicle'
    model = api.Model(where, 1, model)
    local found = api.EntityArg(where, 2, vehicle, 'Vehicle', 'vehicle')
    seat = api.Seat(where, 3, seat, -1)
    if found == nil or api.State(found) == nil then
        api.Fail('%s: argument 2 (vehicle) is no vehicle in the world', where)
    end
    local id, why = E(where).createInVehicle(model, found.Id, seat)
    if not id then
        if why == 'taken' then api.Fail('%s: seat %d is taken', where, seat) end
        if why == 'limit' then api.Fail('%s: the server or this resource is at its entity limit', where) end
        if why == 'state' then api.Fail('%s: the model or the seat is not one', where) end
        api.Fail('%s: %s', where, why)
    end
    return api.EntityOf(id)
end)

Ped:Function('Get', function(id)
    local found = api.EntityOf(api.Arg('Ped.Get', 1, id, 'integer', 'id'))
    return api.Is(found, 'Ped') and found or nil
end)

Ped:Function('All', function() return api.EntityList({ ped = true }) end)

-- A method that reads: `default` when the ped is gone.
local function reader(name, primitive, default)
    Ped:Method(name, function(self)
        local found = api.State(self)
        if not found then return default end
        local value = E('ped:' .. name)[primitive](found.id)
        if value == nil then return default end
        return value
    end)
end

-- A method that changes one value, checked by `check(where, value)`.
local function setter(name, primitive, check)
    Ped:Method(name, function(self, value)
        local where = 'ped:' .. name
        value = check(where, value)
        local found = api.State(self)
        if not found then return false, 'gone' end
        return api.Answer(where, E(where)[primitive](found.id, value))
    end)
end

local function boolean(name)
    return function(where, value) return api.Arg(where, 1, value, 'boolean', name) end
end

reader('GetHealth', 'health', nil)
setter('SetHealth', 'setHealth', function(where, value)
    return api.Number(where, 1, value, 0, 1000, 'health')
end)
reader('GetMaxHealth', 'maxHealth', nil)
setter('SetMaxHealth', 'setMaxHealth', function(where, value)
    return api.Number(where, 1, value, 1, 1000, 'max')
end)
reader('GetArmour', 'armour', nil)
setter('SetArmour', 'setArmour', function(where, value)
    return api.Number(where, 1, value, 0, 100, 'armour')
end)
reader('IsDead', 'dead', false)

Ped:Method('Revive', function(self, health)
    local where = 'ped:Revive'
    if health ~= nil then health = api.Number(where, 1, health, 1, 1000, 'health') end
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).revive(found.id, health))
end)
reader('IsInvincible', 'invincible', false)
setter('SetInvincible', 'setInvincible', boolean('on'))
reader('IsFrozen', 'pedFrozen', false)
setter('SetFrozen', 'setPedFrozen', boolean('on'))
setter('GiveWeapon', 'setWeapon', function(where, value) return api.Weapon(where, 1, value) end)

Ped:Method('RemoveWeapon', function(self)
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer('ped:RemoveWeapon', E('ped:RemoveWeapon').setWeapon(found.id, 0))
end)

reader('GetWeapon', 'weapon', nil)

Ped:Method('SetSkin', function(self, skin)
    local where = 'ped:SetSkin'
    local model, pieces, colours, height = api.Skin(where, 1, skin)
    local found = api.State(self)
    if not found then return false, 'gone' end
    local ok, why = E(where).setSkin(found.id, model, pieces, colours, height)
    if not ok and why == 'state' then
        api.Fail("%s: the skin's model is not this ped's; create the ped with it", where)
    end
    return api.Answer(where, ok, why)
end)

Ped:Method('GetSkin', function(self)
    local found = api.State(self)
    if not found then return nil end
    local model, pieces, colours, height = E('ped:GetSkin').skin(found.id)
    if model == nil then return nil end
    return api.SkinOf(model, pieces, colours, height)
end)

Ped:Method('ClearSkin', function(self)
    local where = 'ped:ClearSkin'
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setSkin(found.id, 0, {}, {}, 0))
end)

Ped:Method('GetGroup', function(self)
    local found = api.State(self)
    if not found then return nil end
    local hash = E('ped:GetGroup').group(found.id)
    return hash and api.RelationshipGroupOf(hash) or nil
end)

Ped:Method('SetGroup', function(self, group)
    local hash = api.RelationshipGroupHash('ped:SetGroup', 1, group)
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer('ped:SetGroup', E('ped:SetGroup').setGroup(found.id, hash))
end)

Ped:Method('GetVehicle', function(self)
    local found = api.State(self)
    if not found then return nil end
    local vehicle = E('ped:GetVehicle').seat(found.id)
    return vehicle and api.EntityOf(vehicle) or nil
end)

Ped:Method('GetSeat', function(self)
    local found = api.State(self)
    if not found then return nil end
    local _, seat = E('ped:GetSeat').seat(found.id)
    return seat
end)

Ped:Method('PutInVehicle', function(self, vehicle, seat)
    local where = 'ped:PutInVehicle'
    vehicle = api.EntityArg(where, 1, vehicle, 'Vehicle', 'vehicle')
    seat = api.Seat(where, 2, seat, -1)
    local found = api.State(self)
    if not found or vehicle == nil or api.State(vehicle) == nil then return false, 'gone' end
    return api.Answer(where, E(where).putIn(found.id, vehicle.Id, seat))
end)

-- Orders ---------------------------------------------------------------------------------------

local function order(self, where, task, ...)
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).task(found.id, task, ...))
end

local function speed(where, index, value)
    if value == nil then return 1 end
    return api.Number(where, index, value, 0, 65, 'speed')
end

Ped:Method('StandStill', function(self) return order(self, 'ped:StandStill', 'stand') end)
Ped:Method('Wander', function(self) return order(self, 'ped:Wander', 'wander') end)
Ped:Method('ClearTask', function(self) return order(self, 'ped:ClearTask', 'stand') end)

Ped:Method('GoTo', function(self, position, pace)
    local where = 'ped:GoTo'
    local x, y, z = api.Position(where, 1, position)
    return order(self, where, 'goTo', x, y, z, speed(where, 2, pace))
end)

Ped:Method('Follow', function(self, target, distance, pace)
    local where = 'ped:Follow'
    target = api.TargetId(where, 1, target)
    distance = distance == nil and 1 or api.Number(where, 2, distance, 0, 300, 'distance')
    return order(self, where, 'follow', target, 0, -distance, 0, speed(where, 3, pace))
end)

Ped:Method('FollowAtOffset', function(self, target, offset, pace)
    local where = 'ped:FollowAtOffset'
    target = api.TargetId(where, 1, target)
    offset = api.AsVector(3, where, 2, offset, 'offset')
    return order(self, where, 'follow', target, offset.x, offset.y, offset.z, speed(where, 3, pace))
end)

Ped:Method('EnterVehicle', function(self, vehicle, seat)
    local where = 'ped:EnterVehicle'
    vehicle = api.EntityArg(where, 1, vehicle, 'Vehicle', 'vehicle')
    seat = api.Seat(where, 2, seat, -1)
    if vehicle == nil or api.State(vehicle) == nil then return false, 'gone' end
    return order(self, where, 'enterVehicle', vehicle.Id, seat)
end)

Ped:Method('LeaveVehicle', function(self) return order(self, 'ped:LeaveVehicle', 'leaveVehicle') end)

Ped:Method('TurnTo', function(self, heading)
    local where = 'ped:TurnTo'
    heading = api.Number(where, 1, heading, -1e9, 1e9, 'heading')
    return order(self, where, 'turn', heading)
end)

Ped:Method('RideWith', function(self, player)
    local where = 'ped:RideWith'
    local id = api.PlayerId(player)
    if id == nil then
        api.Fail('%s: argument 1 (player) must be a Player or its id', where)
    end
    return order(self, where, 'ride', id)
end)

local ANIMATION_OPTIONS = {
    'duration', 'flags', 'aiFlags', 'ikFlags', 'blendInDuration', 'blendOutDuration',
}
-- The longest dictionary or clip name (the session's MAX_ANIMATION_TEXT): the game's longest
-- dictionary name is 120 characters, its longest clip name 108.
local MAX_ANIMATION_NAME = 128
-- How long a clip blends in and out when the script does not say, and at most, in
-- milliseconds (the session's DEFAULT_BLEND_MS and MAX_BLEND_MS).
local DEFAULT_BLEND = 125
local MAX_BLEND = 10000

local function animationBlend(where, value, what)
    value = api.Arg(where, 3, value, 'integer?', 'options.' .. what)
    if value == nil then return DEFAULT_BLEND end
    if value < 0 or value > MAX_BLEND then
        api.Fail('%s: options.%s is 0 to %d milliseconds', where, what, MAX_BLEND)
    end
    return value
end

Ped:Method('PlayAnimation', function(self, dictionary, name, options)
    local where = 'ped:PlayAnimation'
    api.Arg(where, 1, dictionary, 'string', 'dictionary')
    api.Arg(where, 2, name, 'string', 'name')
    options = api.Arg(where, 3, options, 'table?', 'options') or {}
    for key in pairs(options) do
        local known = false
        for _, allowed in ipairs(ANIMATION_OPTIONS) do known = known or key == allowed end
        if not known then api.Unknown('ped:PlayAnimation options', key, ANIMATION_OPTIONS) end
    end
    local duration = api.Arg(where, 3, options.duration, 'integer?', 'options.duration') or -1
    local flags = api.Arg(where, 3, options.flags, 'integer?', 'options.flags') or 0
    local aiFlags = api.Arg(where, 3, options.aiFlags, 'integer?', 'options.aiFlags') or 0
    local ikFlags = api.Arg(where, 3, options.ikFlags, 'integer?', 'options.ikFlags') or 0
    local blendIn = animationBlend(where, options.blendInDuration, 'blendInDuration')
    local blendOut = animationBlend(where, options.blendOutDuration, 'blendOutDuration')
    if dictionary == '' or name == '' or #dictionary > MAX_ANIMATION_NAME
        or #name > MAX_ANIMATION_NAME then
        api.Fail('%s: the dictionary and the clip are names of 1 to %d bytes', where,
            MAX_ANIMATION_NAME)
    end
    return order(self, where, 'animation', dictionary, name, duration, flags, aiFlags, ikFlags,
        blendIn, blendOut)
end)

Ped:Method('Attack', function(self, target)
    local where = 'ped:Attack'
    if type(target) == 'table' and api.Is(target, 'Vehicle') then
        api.Fail('%s: argument 1 (target) must be a Player or a Ped, or its id', where)
    end
    target = api.TargetId(where, 1, target)
    if target == self.Id then api.Fail('%s: a ped does not fight itself', where) end
    return order(self, where, 'combat', target)
end)

Ped:Method('Flee', function(self, target)
    local where = 'ped:Flee'
    if type(target) == 'table' and api.Is(target, 'Vehicle') then
        api.Fail('%s: argument 1 (target) must be a Player or a Ped, or its id', where)
    end
    target = api.TargetId(where, 1, target)
    if target == self.Id then api.Fail('%s: a ped does not flee from itself', where) end
    return order(self, where, 'flee', target)
end)

Ped:Method('Cower', function(self) return order(self, 'ped:Cower', 'cower') end)

-- A driving order's speed in metres a second, and a drive to a place's stop range in metres (the
-- session's MIN_/MAX_DRIVE_SPEED and MIN_/MAX_STOP_RANGE; nil leaves the server's default).
local MIN_DRIVE_SPEED, MAX_DRIVE_SPEED = 1, 60
local MIN_STOP_RANGE, MAX_STOP_RANGE = 5, 200
local DRIVE_OPTIONS = { 'speed', 'stopRange' }

local function driveSpeed(where, index, value)
    if value == nil then return nil end
    return api.Number(where, index, value, MIN_DRIVE_SPEED, MAX_DRIVE_SPEED, 'speed')
end

Ped:Method('Drive', function(self, pace)
    local where = 'ped:Drive'
    return order(self, where, 'drive', driveSpeed(where, 1, pace))
end)

Ped:Method('DriveTo', function(self, position, options)
    local where = 'ped:DriveTo'
    local x, y, z = api.Position(where, 1, position)
    options = api.Arg(where, 2, options, 'table?', 'options') or {}
    for key in pairs(options) do
        local known = key == 'speed' or key == 'stopRange'
        if not known then api.Unknown('ped:DriveTo options', key, DRIVE_OPTIONS) end
    end
    local stop = options.stopRange
    if stop ~= nil then
        stop = api.Number(where, 2, stop, MIN_STOP_RANGE, MAX_STOP_RANGE, 'options.stopRange')
    end
    return order(self, where, 'driveTo', x, y, z, driveSpeed(where, 2, options.speed), stop)
end)

Ped:Method('GetTask', function(self)
    local found = api.State(self)
    if not found then return nil end
    return E('ped:GetTask').currentTask(found.id)
end)

-- Hooks ----------------------------------------------------------------------------------------

-- Who hit or killed: a Player (an id; one who left a short while ago too), a Ped (a reference),
-- or nobody.
local function someone(value)
    if mathtype(value) == 'integer' then return api.Hitter(value) end
    if type(value) == 'table' then return api.EntityRef(value) end
    return nil
end

local function pedOf(ref)
    local ped = api.EntityRef(ref)
    if api.Is(ped, 'Ped') then return ped end
end

Ped:Hook('OnDamaged', { from = function(ref, hit)
    local ped = pedOf(ref)
    if ped == nil or type(hit) ~= 'table' then return end
    return ped, {
        attacker = someone(hit.attacker), weapon = hit.weapon, damage = hit.damage,
        health = hit.health, armourDamage = hit.armourDamage or 0, armour = hit.armour or 0,
        bone = hit.bone, part = hit.part,
    }
end })

Ped:Hook('OnDied', { from = function(ref, death)
    local ped = pedOf(ref)
    if ped == nil or type(death) ~= 'table' then return end
    return ped, { killer = someone(death.killer), weapon = death.weapon, bone = death.bone, part = death.part }
end })

Ped:Hook('OnTaskEnded', { from = function(ref, task, number)
    local ped = pedOf(ref)
    if ped == nil then return end
    return ped, task, number
end })

Ped:Hook('OnRevived', { from = function(ref)
    return pedOf(ref)
end })
