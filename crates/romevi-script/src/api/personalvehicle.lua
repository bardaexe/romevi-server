-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- PersonalVehicle (3.50): a vehicle a player owns, in the world or put away. The server holds them all
-- (crates/romevi-server/src/app/personal_vehicles); this class checks what a script gives, and
-- turns the server's record into what a script sees. An owner is a key: the portal account, or
-- '#<player id>' for a player without one, whose vehicles go with them.
--
-- P.personalGet(id) gives the record and the id of its vehicle in the world (nil while it is put
-- away); P.personalChange(id, { <what> = value }) makes one change. A call waits for the hook
-- OnCalling of every resource; its answer comes back by the internal hook ANSWERED.
local api, P = ...
local type, next, pairs, ipairs = type, next, pairs, ipairs

-- The limits of the server's record.rs.
local MAX_NAME, MAX_DATA, MAX_ADMITTED = 64, 16384, 64
local FULL_HEALTH, WRECKED = 1000, -4000
local ANSWERED, WENT_OUT = 'romevi:personalVehicleAnswered', 'romevi:personalVehicleOut'
-- What its icon is unless a script says otherwise: the one the game has for the player's own car.
local ICON = 'blip_car'

local PersonalVehicle = api.Class('PersonalVehicle', { var = 'personal' })
local waiting = {}   -- a call's number -> its promise
local icons = {}     -- id -> { options of ShowOnMap, the blip while it is out }
local answering, following = false, false

local function server(where)
    if not P.personalGet then api.Fail('%s: only on a running server', where) end
end

local function object(id, model)
    return PersonalVehicle:Cached(id, function()
        return PersonalVehicle:New({ id = id, model = model })
    end)
end

local function find(id)
    local record = P.personalGet(id)
    return record and object(id, record.model) or nil
end

-- Its record and its vehicle's id; nil once it was removed.
local function now(self, where)
    server(where)
    return P.personalGet(api.Data(self).id)
end

local function said(where, value, why)
    if value ~= nil then return value end
    return api.Answer(where, false, why)
end

local function list(ids)
    local all = {}
    for _, id in ipairs(ids) do all[#all + 1] = find(id) end
    return all
end

-- What a script gives ---------------------------------------------------------------------------

-- An owner: a Player or a portal account. Nil when that player is gone.
local function ownerKey(where, index, value)
    if api.Is(value, 'Player') then return P.personalOwner(value.Id) end
    if type(value) ~= 'string' then
        api.Fail('%s: argument %d (owner) must be a Player or a portal account, not %s', where, index,
            api.ClassOf(value) or type(value))
    end
    return api.AccountKey(where, index, value)
end

local function known(what, options, names)
    for key in pairs(options) do
        local found = false
        for _, name in ipairs(names) do found = found or key == name end
        if not found then api.Unknown(what, key, names) end
    end
end

local function nameOf(where, index, value)
    if value == nil then return nil end
    api.Arg(where, index, value, 'string', 'name')
    if value == '' or #value > MAX_NAME or value:find('%c') then
        api.Fail('%s: argument %d (name) must be 1 to %d bytes without control characters', where, index, MAX_NAME)
    end
    return value
end

local function encoded(where, all)
    if next(all) == nil then return '' end
    local text = api.DataValue(where, all)
    if #text > MAX_DATA then
        api.Fail('%s: its data would be %d bytes as JSON; at most %d', where, #text, MAX_DATA)
    end
    return text
end

local function dataOf(where, value)
    if value == nil then return nil end
    for key in pairs(api.Arg(where, 2, value, 'table', 'data')) do api.DataKey(where, key) end
    local text = encoded(where, value)
    return text ~= '' and text or nil
end

local STATE = {
    'engineHealth', 'bodyHealth', 'fuel', 'dirt', 'locked', 'destroyed', 'doorsOff', 'tyresBurst', 'windowsGone',
}

-- A state a script gives, in full for the server: what is left out stays as in `before`.
local function condition(where, index, state, before)
    known('A vehicle state', api.Arg(where, index, state, 'table', 'state'), STATE)
    local function number(name, low, high, held)
        if state[name] == nil then return held end
        return api.Number(where, index, state[name], low, high, 'state.' .. name)
    end
    local function flag(name, held)
        if state[name] == nil then return held end
        return api.Arg(where, index, state[name], 'boolean', 'state.' .. name)
    end
    local broken = api.BrokenParts(where, state, { before.doorsOff, before.tyresBurst, before.windowsGone })
    return {
        engine = number('engineHealth', WRECKED, FULL_HEALTH, before.engine),
        body = number('bodyHealth', 0, FULL_HEALTH, before.body),
        fuel = number('fuel', 0, 1, before.fuel),
        dirt = number('dirt', 0, 1, before.dirt),
        locked = flag('locked', before.locked),
        destroyed = flag('destroyed', before.destroyed),
        doorsOff = broken[1],
        tyresBurst = broken[2],
        windowsGone = broken[3],
    }
end

local WHOLE = {
    engine = FULL_HEALTH, body = FULL_HEALTH, locked = false, destroyed = false, doorsOff = 0, tyresBurst = 0,
    windowsGone = 0,
}

-- The record of a new vehicle of `owner`; `options` were checked for unknown keys.
local function described(where, owner, options)
    local persist = api.Arg(where, 2, options.persist, 'boolean?', 'persist')
    return {
        owner = owner,
        model = 0,
        name = nameOf(where, 2, options.name),
        data = dataOf(where, options.data),
        kept = persist ~= false,
    }
end

-- What a script sees ----------------------------------------------------------------------------

local function stateOf(record)
    local held = record.condition
    local state = {
        engineHealth = held.engine, bodyHealth = held.body, fuel = held.fuel, dirt = held.dirt,
        locked = held.locked, destroyed = held.destroyed,
    }
    return api.BrokenLists(state, { held.doorsOff, held.tyresBurst, held.windowsGone })
end

local function partsOf(record)
    if record.preset == 0 and #record.parts == 0 then return nil end
    return { preset = record.preset, parts = record.parts }
end

local function accountOf(owner)
    return owner:sub(1, 1) ~= '#' and owner or nil
end

local function playerOf(owner)
    local id = P.personalPlayer(owner)
    return id and api.Player(id) or nil
end

local function accessOf(record)
    local access = record.access
    if type(access) == 'string' then return access end
    local admitted = {}
    for _, owner in ipairs(access.listed) do admitted[#admitted + 1] = accountOf(owner) or playerOf(owner) end
    return admitted
end

local function placeOf(record)
    local place = record.place
    if not place then return nil end
    local at = place.position
    return api.Vector(3, at[1], at[2], at[3]), place.heading
end

-- Everything of a record, for GetInfo and OnRemoved.
local function info(id, record)
    local position, heading = placeOf(record)
    return {
        id = id, model = record.model, account = accountOf(record.owner), name = record.name,
        plate = record.plate, parts = partsOf(record), data = api.DataDecoded(record.data) or {},
        persist = record.kept, access = accessOf(record), state = stateOf(record),
        position = position, heading = heading,
    }
end

-- Its icon --------------------------------------------------------------------------------------

local function follow(id)
    local icon = icons[id]
    if not icon then return end
    if icon.blip then
        icon.blip:Delete()
        icon.blip = nil
    end
    local record, entity = P.personalGet(id)
    local owner, vehicle = record and playerOf(record.owner), entity and api.EntityOf(entity)
    if not owner or not vehicle then return end
    icon.blip = api.Public('Blip').Create(vehicle, {
        sprite = icon.sprite or ICON, colour = icon.colour, label = icon.label or record.name, visibleTo = owner,
    })
end

-- The class -------------------------------------------------------------------------------------

PersonalVehicle:Function('Add', function(owner, options)
    local where = 'PersonalVehicle.Add'
    server(where)
    known('A personal vehicle option', api.Arg(where, 2, options, 'table', 'options'),
        { 'model', 'name', 'plate', 'parts', 'data', 'state', 'persist' })
    local key = ownerKey(where, 1, owner)
    if not key then return nil, 'gone' end
    local record = described(where, key, options)
    record.model = api.Model(where, 2, options.model)
    if options.plate ~= nil then record.plate = api.Plate(where, 2, options.plate, 'plate') end
    if options.parts ~= nil then record.preset, record.parts = api.VehicleParts(where, 2, options.parts) end
    if options.state ~= nil then record.condition = condition(where, 2, options.state, WHOLE) end
    local id, why = P.personalAdd(record)
    if id then return find(id) end
    api.Answer(where, false, why)
    return nil, why
end)

PersonalVehicle:Function('AddFrom', function(owner, vehicle, options)
    local where = 'PersonalVehicle.AddFrom'
    server(where)
    options = api.Arg(where, 3, options, 'table?', 'options') or {}
    known('A personal vehicle option', options, { 'name', 'data', 'persist' })
    vehicle = api.Arg(where, 2, vehicle, 'Vehicle', 'vehicle')
    local key = ownerKey(where, 1, owner)
    if not key then return nil, 'gone' end
    local id, why = P.personalAddFrom(vehicle.Id, described(where, key, options))
    if id then return find(id) end
    api.Answer(where, false, why)
    return nil, why
end)

PersonalVehicle:Function('Get', function(id)
    server('PersonalVehicle.Get')
    api.Arg('PersonalVehicle.Get', 1, id, 'integer', 'id')
    return id > 0 and find(id) or nil
end)

PersonalVehicle:Function('All', function()
    server('PersonalVehicle.All')
    return list(P.personalList())
end)

PersonalVehicle:Function('GetOf', function(owner)
    server('PersonalVehicle.GetOf')
    local key = ownerKey('PersonalVehicle.GetOf', 1, owner)
    return key and list(P.personalList(key)) or {}
end)

PersonalVehicle:Function('FromVehicle', function(vehicle)
    local where = 'PersonalVehicle.FromVehicle'
    server(where)
    local id = P.personalOf(api.Arg(where, 1, vehicle, 'Vehicle', 'vehicle').Id)
    return id and find(id) or nil
end)

PersonalVehicle:Property('Id', function(self) return api.Data(self).id end)
PersonalVehicle:Property('Model', function(self) return api.Data(self).model end)

-- A method that reads one thing of the record: `read(record, entity, id)`.
local function reader(name, read)
    PersonalVehicle:Method(name, function(self)
        local record, entity = now(self, 'personal:' .. name)
        if not record then return nil end
        return read(record, entity, api.Data(self).id)
    end)
end

reader('GetAccount', function(record) return accountOf(record.owner) end)
reader('GetOwner', function(record) return playerOf(record.owner) end)
reader('GetName', function(record) return record.name end)
reader('GetPlate', function(record) return record.plate end)
reader('GetParts', partsOf)
reader('GetState', stateOf)
reader('GetAccess', accessOf)
reader('GetAllData', function(record) return api.DataDecoded(record.data) or {} end)
reader('GetVehicle', function(_, entity) return entity and api.EntityOf(entity) end)
reader('GetPosition', placeOf)
reader('GetInfo', function(record, _, id) return info(id, record) end)

PersonalVehicle:Method('Exists', function(self) return now(self, 'personal:Exists') ~= nil end)

PersonalVehicle:Method('IsOut', function(self)
    local _, entity = now(self, 'personal:IsOut')
    return entity ~= nil
end)

PersonalVehicle:Method('IsPersisted', function(self)
    local record = now(self, 'personal:IsPersisted')
    return record ~= nil and record.kept
end)

local function change(self, where, what)
    server(where)
    return said(where, P.personalChange(api.Data(self).id, what))
end

PersonalVehicle:Method('SetOwner', function(self, owner, options)
    local where = 'personal:SetOwner'
    server(where)
    options = api.Arg(where, 2, options, 'table?', 'options') or {}
    known('An owner option', options, { 'persist' })
    local persist = api.Arg(where, 2, options.persist, 'boolean?', 'persist')
    local record = now(self, where)
    local key = ownerKey(where, 1, owner)
    if not record or not key then return false, 'gone' end
    if persist == nil then persist = record.kept end
    return change(self, where, { owner = { owner = key, kept = persist } })
end)

PersonalVehicle:Method('SetName', function(self, name)
    return change(self, 'personal:SetName', { name = nameOf('personal:SetName', 1, name) or '' })
end)

PersonalVehicle:Method('SetPlate', function(self, text)
    return change(self, 'personal:SetPlate', { plate = api.Plate('personal:SetPlate', 1, text, 'text') })
end)

PersonalVehicle:Method('SetParts', function(self, parts)
    local preset, hashes = 0, {}
    if parts ~= nil then preset, hashes = api.VehicleParts('personal:SetParts', 1, parts) end
    return change(self, 'personal:SetParts', { parts = { preset = preset, parts = hashes } })
end)

PersonalVehicle:Method('SetState', function(self, state)
    local where = 'personal:SetState'
    api.Arg(where, 1, state, 'table', 'state')
    local record = now(self, where)
    if not record then return false, 'gone' end
    return change(self, where, { condition = condition(where, 1, state, record.condition) })
end)

PersonalVehicle:Method('Repair', function(self)
    return change(self, 'personal:Repair', 'repair')
end)

PersonalVehicle:Method('SetAccess', function(self, who)
    local where = 'personal:SetAccess'
    server(where)
    if who == 'everyone' or who == 'owner' then return change(self, where, { access = who }) end
    if type(who) ~= 'table' or api.ClassOf(who) then
        api.Fail("%s: argument 1 (who) must be 'everyone', 'owner' or a list of players and accounts", where)
    end
    api.WholeList(where, 'who', who)
    if #who > MAX_ADMITTED then api.Fail('%s: at most %d players', where, MAX_ADMITTED) end
    local keys = {}
    for _, one in ipairs(who) do keys[#keys + 1] = ownerKey(where, 1, one) end
    return change(self, where, { access = { listed = keys } })
end)

PersonalVehicle:Method('SetData', function(self, key, value)
    local where = 'personal:SetData'
    key = api.DataKey(where, key)
    local text = api.DataValue(where, value)
    local record = now(self, where)
    if not record then return false, 'gone' end
    local all = api.DataDecoded(record.data) or {}
    all[key] = api.DataDecoded(text)
    return change(self, where, { data = encoded(where, all) })
end)

PersonalVehicle:Method('GetData', function(self, key)
    key = api.DataKey('personal:GetData', key)
    local record = now(self, 'personal:GetData')
    local all = record and api.DataDecoded(record.data)
    return all and all[key]
end)

-- In the world ----------------------------------------------------------------------------------

-- A place a script gives; without a bucket, the one its owner is in.
local function spot(self, where, position, heading, bucket)
    local x, y, z, w = api.Position(where, 1, position)
    heading = api.Arg(where, 2, heading, 'number?', 'heading') or w or 0.0
    bucket = api.MarkBucket(where, 3, bucket)
    if bucket == nil then
        local record = now(self, where)
        local owner = record and playerOf(record.owner)
        bucket = owner and owner:GetBucket().Id or 0
    end
    return { position = { x, y, z }, heading = heading, bucket = bucket }
end

PersonalVehicle:Method('Spawn', function(self, position, heading, bucket)
    local where = 'personal:Spawn'
    server(where)
    local entity, why = P.personalSpawn(api.Data(self).id, spot(self, where, position, heading, bucket))
    if entity then return api.EntityOf(entity) end
    api.Answer(where, false, why)
    return nil, why
end)

local function answered(number, entity, why)
    local promise = waiting[number]
    if not promise then return end
    waiting[number] = nil
    if entity then return api.Resolve(promise, api.EntityOf(entity)) end
    api.Resolve(promise, nil, why)
end

local function call(self, where, place)
    if not answering then
        answering = true
        api.Listen(ANSWERED, answered, where)
    end
    local promise = api.NewPromise()
    local number, why = P.personalCall(api.Data(self).id, place)
    if number then
        waiting[number] = promise
    else
        api.Answer(where, false, why)
        api.Resolve(promise, nil, why)
    end
    return promise
end

PersonalVehicle:Method('Call', function(self)
    server('personal:Call')
    return call(self, 'personal:Call')
end)

PersonalVehicle:Method('Deliver', function(self, position, heading, bucket)
    local where = 'personal:Deliver'
    server(where)
    return call(self, where, spot(self, where, position, heading, bucket))
end)

PersonalVehicle:Method('Store', function(self)
    server('personal:Store')
    return said('personal:Store', P.personalStore(api.Data(self).id))
end)

PersonalVehicle:Method('Remove', function(self, options)
    local where = 'personal:Remove'
    server(where)
    options = api.Arg(where, 1, options, 'table?', 'options') or {}
    known('A remove option', options, { 'keepVehicle' })
    local keep = api.Arg(where, 1, options.keepVehicle, 'boolean?', 'keepVehicle') == true
    return said(where, P.personalRemove(api.Data(self).id, keep))
end)

PersonalVehicle:Method('ShowOnMap', function(self, options)
    local where = 'personal:ShowOnMap'
    server(where)
    if type(options) ~= 'boolean' then options = api.Arg(where, 1, options, 'table?', 'options') or {} end
    local id = api.Data(self).id
    if not now(self, where) then return false, 'gone' end
    if options == false then
        local icon = icons[id]
        icons[id] = nil
        if icon and icon.blip then icon.blip:Delete() end
        return true
    end
    if options == true then options = {} end
    known('An icon option', options, { 'sprite', 'colour', 'label' })
    if not following then
        following = true
        api.Listen(WENT_OUT, follow, where)
    end
    local before = icons[id]
    icons[id] = {
        sprite = options.sprite, colour = options.colour, label = options.label, blip = before and before.blip,
    }
    follow(id)
    return true
end)

-- Hooks -----------------------------------------------------------------------------------------

local function told(id, ...)
    local personal = find(id)
    if personal then return personal, ... end
end

PersonalVehicle:Hook('OnAdded', { from = told })
PersonalVehicle:Hook('OnChanged', { from = told })
PersonalVehicle:Hook('OnCalling', { asks = true, from = told })
PersonalVehicle:Hook('OnCalled', { from = function(id, vehicle, how) return told(id, api.EntityRef(vehicle), how) end })
PersonalVehicle:Hook('OnStored', { from = told })
PersonalVehicle:Hook('OnDestroyed', { from = told })
PersonalVehicle:Hook('OnRemoved', { from = function(id, model, record, reason)
    icons[id] = nil
    return object(id, model), info(id, record), reason
end })

PersonalVehicle:ToString(function(self)
    return ('PersonalVehicle %d'):format(api.Data(self).id)
end)
