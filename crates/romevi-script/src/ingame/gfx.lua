-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

-- Gfx inside an in-game function: one of the resource's `gfx_movies` drawn over this player's
-- game by the game's own UI player. Runs after ingame/dui.lua.
--
-- The game's primitives (ingame/game/gfx.rs): gfxCreate(file, x, y, width, height, order) -> id,
-- or nil while the resource's files have not come to this game yet;
-- gfxPlace(id, x, y, width, height, order); gfxShow(id, shown); gfxSet(id, path, value);
-- gfxGet(id, path) -> value; gfxCall(id, path, ...) -> value; gfxDelete(id) -> boolean. Each
-- raises with the reason. A movie goes when the run that made it ends; P.gfxGone(id) then
-- forgets the object.
local api, P = ...
local pairs, ipairs = pairs, ipairs

-- Where a movie goes when no place is given: the whole screen, under the other movies.
local DEFAULT_PLACE = { x = 0.0, y = 0.0, width = 1.0, height = 1.0, order = 0 }
local PLACE_KEYS = { 'x', 'y', 'width', 'height', 'order' }

-- A run started at the join is there before the resource's files: how often Create looks for them,
-- and how long at most, in milliseconds.
local LOOKS_EVERY, COMES_WITHIN = 100, 300000

local Gfx = api.Class('Gfx', { var = 'gfx', noun = 'game movie' })
local live = {}  -- id -> Gfx

-- The place `given` asks for, the rest from `base`.
local function place(where, index, given, base)
    given = api.Arg(where, index, given, 'table?', 'options') or {}
    for key in pairs(given) do
        local found = false
        for _, name in ipairs(PLACE_KEYS) do
            if key == name then found = true end
        end
        if not found then api.Unknown('A ' .. where .. ' option', key, PLACE_KEYS) end
    end
    local at = {}
    for _, key in ipairs(PLACE_KEYS) do
        local kind = key == 'order' and 'integer?' or 'number?'
        local value = api.Arg(where, index, given[key], kind, key)
        if value == nil then value = base[key] end
        at[key] = value
    end
    return at
end

local function alive(gfx, where)
    local state = api.Data(gfx)
    if not live[state.id] then api.Fail('%s: this movie was deleted', where) end
    return state
end

Gfx:Function('Create', function(file, given)
    local where = 'Gfx.Create'
    file = api.Arg(where, 1, file, 'string', 'file')
    local at = place(where, 2, given, DEFAULT_PLACE)
    local id = P.gfxCreate(file, at.x, at.y, at.width, at.height, at.order)
    local waited = 0
    while not id do
        if waited >= COMES_WITHIN then
            api.Fail('%s: the files of this resource have not come to this game', where)
        end
        api.Wait(LOOKS_EVERY, where)
        waited = waited + LOOKS_EVERY
        id = P.gfxCreate(file, at.x, at.y, at.width, at.height, at.order)
    end
    local gfx = Gfx:New({ id = id, file = file, place = at, shown = true })
    live[id] = gfx
    return gfx
end)

Gfx:Property('Id', function(gfx) return api.Data(gfx).id end)
Gfx:Property('File', function(gfx) return api.Data(gfx).file end)
Gfx:Property('Shown', function(gfx) return api.Data(gfx).shown end)

Gfx:Method('Place', function(gfx, given)
    local where = 'gfx:Place'
    local state = alive(gfx, where)
    local at = place(where, 1, given, state.place)
    P.gfxPlace(state.id, at.x, at.y, at.width, at.height, at.order)
    state.place = at
    return true
end)

Gfx:Method('Show', function(gfx, shown)
    local where = 'gfx:Show'
    local state = alive(gfx, where)
    shown = api.Arg(where, 1, shown, 'boolean?', 'shown') ~= false
    P.gfxShow(state.id, shown)
    state.shown = shown
    return true
end)

Gfx:Method('Set', function(gfx, path, value)
    local where = 'gfx:Set'
    local state = alive(gfx, where)
    path = api.Arg(where, 1, path, 'string', 'path')
    P.gfxSet(state.id, path, value)
    return true
end)

Gfx:Method('Get', function(gfx, path)
    local where = 'gfx:Get'
    local state = alive(gfx, where)
    path = api.Arg(where, 1, path, 'string', 'path')
    return P.gfxGet(state.id, path)
end)

Gfx:Method('Call', function(gfx, path, ...)
    local where = 'gfx:Call'
    local state = alive(gfx, where)
    path = api.Arg(where, 1, path, 'string', 'path')
    return P.gfxCall(state.id, path, ...)
end)

Gfx:Method('Delete', function(gfx)
    local id = api.Data(gfx).id
    if not live[id] then return false end
    live[id] = nil
    return P.gfxDelete(id)
end)

Gfx:ToString(function(gfx)
    local state = api.Data(gfx)
    return 'Gfx ' .. state.id .. ' (' .. state.file .. ')'
end)

function P.gfxGone(id)
    live[id] = nil
end
