-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Occluder: a resource's own box that blocks sight. The server leaves out of each player's view
-- what such a box hides from them, and (with `hit_cover`) refuses or logs a hit through it; the
-- rules are the server's world/sight. A box is its resource's: another resource's are not in
-- Get or All, and they all go when the resource stops. Nothing reaches a game.
--
-- Its private state is { id }; the shape is the server's (`P.occluderShape`).
local api, P = ...
local ipairs, pairs, type = ipairs, pairs, type

local Occluder = api.Class('Occluder', { var = 'occluder' })

local MAX_SIZE, MAX_HEADING, MAX_BUCKET = 2000, 360, 4294967295

local function primitive(where, name)
    local found = P[name]
    if not found then api.Fail('%s: occluders need the server', where) end
    return found
end

local function side(where, value, name)
    return api.Number(where, 2, value, 0.001, MAX_SIZE, name)
end

-- Only `heading` and `bucket` may be in `options`.
local function only(options)
    for key in pairs(options or {}) do
        if key ~= 'heading' and key ~= 'bucket' then
            api.Unknown('An occluder option', key, { 'heading', 'bucket' })
        end
    end
end

local function bucketOf(where, value)
    if value == nil then return nil end
    if type(value) == 'table' and api.ClassOf(value) == 'Bucket' then return value.Id end
    value = api.Arg(where, 3, value, 'integer', 'options.bucket')
    if value < 0 or value > MAX_BUCKET then
        api.Fail('%s: argument 3 (options.bucket) must be from 0 to %d, not %d', where, MAX_BUCKET, value)
    end
    return value
end

Occluder:Function('CreateBox', function(center, size, options)
    local where = 'Occluder.CreateBox'
    local x, y, z = api.Position(where, 1, center, 'center')
    local sides = api.AsVector(3, where, 2, size, 'size')
    local w, l, h = side(where, sides.x, 'size.x'), side(where, sides.y, 'size.y'),
        side(where, sides.z, 'size.z')
    api.Arg(where, 3, options, 'table?', 'options')
    only(options)
    local heading, bucket = 0, nil
    if options and options.heading ~= nil then
        heading = api.Number(where, 3, options.heading, -MAX_HEADING, MAX_HEADING, 'options.heading')
    end
    if options then bucket = bucketOf(where, options.bucket) end
    local id, why = primitive(where, 'makeOccluder')(x, y, z, w, l, h, heading, bucket)
    if not id then
        if why == 'limit' then
            api.Fail('%s: this resource has its most occluders already (4096); delete some first', where)
        end
        if why == 'full' then
            api.Fail('%s: the resources together have the most occluders the server keeps (16384); '
                .. 'one must be deleted or its resource stopped first', where)
        end
        api.Fail('%s: the box is not one the server takes', where)
    end
    return Occluder:Cached(id, function() return Occluder:New({ id = id }) end)
end)

local function present(id)
    return P.occluderShape ~= nil and P.occluderShape(id) ~= nil
end

Occluder:Function('Get', function(id)
    id = api.Arg('Occluder.Get', 1, id, 'integer', 'id')
    if not present(id) then return nil end
    return Occluder:Cached(id, function() return Occluder:New({ id = id }) end)
end)

Occluder:Function('All', function()
    local list = {}
    for i, id in ipairs(primitive('Occluder.All', 'occluderIds')()) do
        list[i] = Occluder:Cached(id, function() return Occluder:New({ id = id }) end)
    end
    return list
end)

Occluder:Property('Id', function(self) return api.Data(self).id end)

Occluder:Method('Exists', function(self) return present(api.Data(self).id) end)

Occluder:Method('GetShape', function(self)
    local x, y, z, w, l, h, heading, bucket = primitive('occluder:GetShape', 'occluderShape')(api.Data(self).id)
    if x == nil then return nil end
    return {
        center = api.Vector(3, x, y, z), size = api.Vector(3, w, l, h), heading = heading,
        bucket = bucket and api.Bucket and api.Bucket(bucket) or bucket,
    }
end)

Occluder:Method('Delete', function(self)
    return primitive('occluder:Delete', 'removeOccluder')(api.Data(self).id) == true
end)

Occluder:ToString(function(self) return 'Occluder ' .. api.Data(self).id end)

-- Marks ---------------------------------------------------------------------------------------
-- What a resource decides of who is shown whom, whatever stands between (players and entities
-- alike: the server knows each by its id). Each is the resource's own, gone when it stops.

local function marks(where, name)
    local found = P[name]
    if not found then api.Fail('%s: sight needs the server', where) end
    return found
end

-- A player's or an entity's id from a Player, an Entity or an id.
local function subjectId(where, index, value, name)
    if type(value) == 'table' then
        if api.Is(value, 'Player') then return value.Id end
        if api.Is(value, 'Entity') then return api.Data(value).id end
        api.Fail('%s: argument %d (%s) must be a Player or an Entity, or its id', where, index, name)
    end
    return api.Arg(where, index, value, 'integer', name)
end

local function viewerId(where, index, value)
    local id = api.PlayerId(value)
    if not id or id <= 0 then
        api.Fail('%s: argument %d (viewer) must be a Player or a player\'s id', where, index)
    end
    return id
end

local function full(where)
    api.Fail('%s: the server holds as many marks as it can (4096); let some go first', where)
end

local function alwaysShown(where, self, shown)
    api.Arg(where, 1, shown, 'boolean', 'shown')
    if not marks(where, 'setAlwaysShown')(self.Id, shown) then full(where) end
end

for _, name in ipairs({ 'Entity', 'Player' }) do
    local Class, noun = api.Extend(name), name == 'Player' and 'player' or 'entity'
    Class:Method('SetAlwaysShown', function(self, shown)
        alwaysShown(noun .. ':SetAlwaysShown', self, shown)
    end)
    Class:Method('IsAlwaysShown', function(self)
        return marks(noun .. ':IsAlwaysShown', 'alwaysShown')(self.Id) == true
    end)
    Class:Method('SetHidden', function(self, hidden)
        local where = noun .. ':SetHidden'
        api.Arg(where, 1, hidden, 'boolean', 'hidden')
        local ok, why = marks(where, 'setHidden')(self.Id, hidden)
        if why == 'limit' then full(where) end
        return api.Answer(where, ok, why)
    end)
    Class:Method('IsHidden', function(self)
        return marks(noun .. ':IsHidden', 'hidden')(self.Id) == true
    end)
    Class:Method('SetShownTo', function(self, viewer, shown)
        local where = noun .. ':SetShownTo'
        local id = viewerId(where, 1, viewer)
        api.Arg(where, 2, shown, 'boolean?', 'shown')
        if id == self.Id then api.Fail('%s: a player always sees themselves', where) end
        if not marks(where, 'setShownTo')(self.Id, id, shown) then full(where) end
    end)
    Class:Method('GetShownTo', function(self, viewer)
        local where = noun .. ':GetShownTo'
        return marks(where, 'shownTo')(self.Id, viewerId(where, 1, viewer))
    end)
end

local Player = api.Extend('Player')

Player:Method('CanSee', function(self, target)
    local id = subjectId('player:CanSee', 1, target, 'target')
    return marks('player:CanSee', 'canSee')(self.Id, id) == true
end)

-- Who came into a player's view and who left it, each direction its own: told only while both
-- are on the server.
local function sides(viewer, target)
    local one, other = api.Player(viewer), api.Player(target)
    if one and other then return one, other end
end

Player:Hook('OnSightGained', { from = sides })

Player:Hook('OnSightLost', { from = sides })

Player:Method('SetSeesAll', function(self, enabled)
    local where = 'player:SetSeesAll'
    api.Arg(where, 1, enabled, 'boolean', 'enabled')
    if not marks(where, 'setSeesAll')(self.Id, enabled) then full(where) end
end)

Player:Method('GetSeesAll', function(self)
    return marks('player:GetSeesAll', 'seesAll')(self.Id) == true
end)
