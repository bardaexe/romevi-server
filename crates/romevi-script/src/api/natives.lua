-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Native (4): the game's own functions, run in one player's game.
--
-- On the server the global `Native` has only `Native.Out`; a native hangs off the player whose
-- game runs it: `player.Native.Ped.NAME(...)` sends the call and goes on, and
-- `player.Native.Await.Ped.NAME(...)` waits in the thread for the game's answer.
--
-- Arguments, by what the script gives (the rules in-game functions share, ingame/api.lua):
--   a Player                     {"player": id}: their ped in the game that runs the call
--   a Vehicle, Ped, Object...    {"entity": id}: that game's entity for the shared one
--   a handle a native gave       its 32 hex digits; only in the game it came from
--   Native.Out(kind)             {"out": kind}: room for the native to write into
--   a Vector3 or a Vector4       {"x", "y", "z"}
--   anything else                as it is; the server checks it against the native's signature
-- Results: an entity is a handle (an opaque value, one per entity and game), a vector a
-- Vector3, what an out parameter got follows the native's own result.
--
-- For the other files: api.NativeOut(value) is the kind of an Out marker (nil when it is not
-- one); api.Handle(player, guid) and api.HandleOf(value) make and read handles.
local api, P = ...
local select, type, rawequal, rawget, setmetatable, tostring, error = select, type, rawequal,
    rawget, setmetatable, tostring, error
local pack, unpack, mathtype = table.pack, table.unpack, math.type

local OUT = { __name = 'Native.Out' }
OUT.__tostring = function(out) return ("Native.Out('%s')"):format(tostring(rawget(out, 1))) end
OUT.__index = function(_, key) api.Fail("Native.Out has no '%s': give it to a native", tostring(key)) end
OUT.__newindex = function() api.Fail('Native.Out cannot be changed') end
local KINDS = { int = true, float = true, bool = true, vector3 = true, entity = true }
local outs = setmetatable({}, { __mode = 'k' })

function api.NativeOut(value)
    return type(value) == 'table' and outs[value] or nil
end

-- Handles: one per entity and game, so that they compare with == and work as table keys.
local HANDLE = { __name = 'handle' }
local handles = setmetatable({}, { __mode = 'k' })   -- handle -> { player, guid }
local byGuid = setmetatable({}, { __mode = 'v' })    -- 'player guid' -> handle
HANDLE.__tostring = function(handle)
    local found = handles[handle]
    return ('Handle %s (player %s)'):format(found.guid, tostring(found.player))
end
HANDLE.__index = function()
    api.Fail("a handle is a game's own value for an entity: give it to that game's natives")
end
HANDLE.__newindex = HANDLE.__index

function api.Handle(player, guid)
    local key = tostring(player) .. ' ' .. guid
    local found = byGuid[key]
    if not found then
        found = setmetatable({}, HANDLE)
        handles[found] = { player = player, guid = guid }
        byGuid[key] = found
    end
    return found
end

function api.HandleOf(value)
    return type(value) == 'table' and handles[value] or nil
end

local Native = api.Group('Native', {
    -- Native.Ped on the server: natives run in a player's game.
    missing = function(key)
        if type(key) ~= 'string' or key:lower() == 'out' then return nil end
        if P.nativeDomain(key) then
            api.Fail("natives run in a player's game: use player.Native.%s.NAME(...), or call it inside an in-game function", key)
        end
        api.Fail('%s', P.noDomain(key))
    end,
})

Native:Function('Out', function(kind)
    if kind == nil then kind = 'int' end
    if mathtype(kind) == 'float' and kind == math.floor(kind) then kind = math.tointeger(kind) end
    if not (KINDS[kind] or (mathtype(kind) == 'integer' and kind >= 1 and kind <= 32)) then
        api.Fail("Native.Out: argument 1 (kind) must be 'int', 'float', 'bool', 'vector3', 'entity' or a number of cells from 1 to 32, not %s", tostring(kind))
    end
    local out = setmetatable({ kind }, OUT)
    outs[out] = kind
    return out
end)

-- One argument as the wire takes it, for a call to `player`'s game.
local function argument(value, player, where, index)
    if type(value) ~= 'table' then return value end
    local kind = outs[value]
    if kind then return { out = kind } end
    local handle = handles[value]
    if handle then
        if handle.player ~= player then
            api.Fail("%s: argument %d is a handle of player %s's game, which means nothing in player %s's: give the API object instead",
                where, index, tostring(handle.player), tostring(player))
        end
        return handle.guid
    end
    if api.Is(value, 'Player') then return { player = value.Id } end
    if api.Is(value, 'Entity') then return { entity = value.Id } end
    if api.Is(value, 'Vector3') or api.Is(value, 'Vector4') then
        return { x = value.x, y = value.y, z = value.z }
    end
    local name = api.ClassOf(value)
    if name then api.Fail('%s: argument %d: a %s cannot be given to a native', where, index, name) end
    return value
end

-- A result as a script sees it.
local function result(value, player)
    if type(value) == 'string' then return api.Handle(player, value) end
    if type(value) == 'table' and type(value.x) == 'number' and type(value.y) == 'number'
        and type(value.z) == 'number' then
        return api.Vector(3, value.x, value.y, value.z)
    end
    return value
end

local function results(player, list)
    for i = 1, list.n do list[i] = result(list[i], player) end
    return unpack(list, 1, list.n)
end

local function call(player, hash, name, where, wait, ...)
    local n = select('#', ...)
    local args = { ... }
    for i = 1, n do args[i] = argument(args[i], player, where, i) end
    if not wait then
        local ok, why = P.nativeCall(player, hash, nil, unpack(args, 1, n))
        if not ok then api.Fail('%s', why) end
        return
    end
    if not api.CanWait() then
        api.Wait(0, where) -- raises: it names where waiting works
    end
    local answer
    local ok, why = P.nativeCall(player, hash, function(...) answer = pack(...) end, unpack(args, 1, n))
    if not ok then api.Fail('%s', why) end
    while not answer do api.Wait(0, where) end
    local status = answer[1]
    if status == 'ok' then
        return results(player, pack(unpack(answer, 2, answer.n)))
    elseif status == 'left' then
        error(api.Quiet(answer[2]), 0)
    end
    api.Fail('%s', answer[2])
end

-- The table of one domain for one player's game.
local function domain(player, name, wait)
    local prefix = wait and 'player.Native.Await.' or 'player.Native.'
    local functions = {}
    local view = {}
    setmetatable(view, {
        __index = function(_, key)
            if type(key) ~= 'string' then api.Fail('Native.%s has no %s', name, tostring(key)) end
            local found = functions[key]
            if found then return found end
            local hash, native = P.nativeFind(name, key)
            if not hash then api.Fail('%s', native) end
            local where = prefix .. name .. '.' .. native
            found = function(...)
                if rawequal((...), view) then
                    api.Fail('%s: natives are called with a dot: %s(...)', where, where)
                end
                return call(player, hash, native, where, wait, ...)
            end
            functions[key] = found
            return found
        end,
        __newindex = function() api.Fail('Native.%s cannot be changed', name) end,
        __tostring = function() return prefix .. name end,
    })
    return view
end

local function natives(player, wait)
    local domains = {}
    local view = {}
    setmetatable(view, {
        __index = function(_, key)
            if not wait and key == 'Await' then
                local awaiting = natives(player, true)
                rawset(view, 'Await', awaiting)
                return awaiting
            end
            if type(key) ~= 'string' or not P.nativeDomain(key) then
                if key == 'Out' then
                    api.Fail('player.Native.Out: Native.Out(kind) is on the global Native')
                end
                api.Fail('%s', P.noDomain(tostring(key)))
            end
            local found = domains[key]
            if not found then
                found = domain(player, key, wait)
                domains[key] = found
            end
            return found
        end,
        __newindex = function() api.Fail('player.Native cannot be changed') end,
        __tostring = function() return wait and 'player.Native.Await' or 'player.Native' end,
    })
    return view
end

local views = setmetatable({}, { __mode = 'k' })

api.Extend('Player'):Property('Native', function(player)
    local found = views[player]
    if not found then
        found = natives(player.Id, false)
        views[player] = found
    end
    return found
end)
