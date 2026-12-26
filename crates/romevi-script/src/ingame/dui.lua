-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

-- Dui inside an in-game function: a page of the resource's `dui_pages` drawn into a picture of
-- its own and shown on flat surfaces in this player's world. Runs after ingame/api.lua.
--
-- The game's primitives (ingame/game/dui.rs): duiCreate(page, width, height, transparent, fps)
-- -> id; duiQuad(id, name, x, y, z, pitch, roll, heading, width, height); duiSend(id, data);
-- duiDelete(id) -> boolean; duiPhone(id, on); duiPhoneApp(id, app); duiPhoneOpen(id) (ingame/game/
-- dui_phone.rs); duiModelScreen(id, models, index, used, hold) -> boolean; duiModelScreenNow(id)
-- -> entity, model, x, y, z, shown, used or nil; duiActionPressed(id, action) -> boolean
-- (ingame/game/dui_model.rs); duiFocus(id, focus, cursor); duiHasFocus(id) -> boolean
-- (ingame/game/dui_focus.rs). Each raises with the reason. A DUI goes when the run that made it
-- ends; P.duiGone(id) then forgets the object.
local api, P = ...
local pairs, ipairs, type, tostring, mathtype = pairs, ipairs, type, tostring, math.type

-- Defaults and bounds; the game checks them again (romevi_session::nui::dui).
local DEFAULT_WIDTH, DEFAULT_HEIGHT, DEFAULT_FPS = 1280, 720, 30

local Dui = api.Class('Dui', { var = 'dui', noun = 'DUI' })
local live = {}  -- id -> Dui

local function options(where, index, given, known)
    given = api.Arg(where, index, given, 'table?', 'options') or {}
    for key in pairs(given) do
        local found = false
        for _, name in ipairs(known) do
            if key == name then found = true end
        end
        if not found then api.Unknown('A ' .. where .. ' option', key, known) end
    end
    return given
end

local function alive(dui, where)
    local state = api.Data(dui)
    if not live[state.id] then api.Fail('%s: this DUI was deleted', where) end
    return state
end

Dui:Function('Create', function(page, given)
    local where = 'Dui.Create'
    page = api.Arg(where, 1, page, 'string', 'page')
    given = options(where, 2, given, { 'width', 'height', 'transparent', 'fps' })
    local width = api.Arg(where, 2, given.width, 'integer?', 'width') or DEFAULT_WIDTH
    local height = api.Arg(where, 2, given.height, 'integer?', 'height') or DEFAULT_HEIGHT
    local transparent = api.Arg(where, 2, given.transparent, 'boolean?', 'transparent') == true
    local fps = api.Arg(where, 2, given.fps, 'integer?', 'fps') or DEFAULT_FPS
    local id = P.duiCreate(page, width, height, transparent, fps)
    local dui = Dui:New({ id = id, page = page, width = width, height = height })
    live[id] = dui
    return dui
end)

Dui:Property('Id', function(dui) return api.Data(dui).id end)
Dui:Property('Page', function(dui) return api.Data(dui).page end)
Dui:Property('Width', function(dui) return api.Data(dui).width end)
Dui:Property('Height', function(dui) return api.Data(dui).height end)

Dui:Method('AddQuad', function(dui, name, given)
    local where = 'dui:AddQuad'
    local state = alive(dui, where)
    name = api.Arg(where, 1, name, 'string', 'name')
    given = options(where, 2, given, { 'position', 'rotation', 'width', 'height' })
    if given.position == nil then api.Fail('%s: options.position is needed', where) end
    local position = api.AsVector(3, where, 2, given.position, 'position')
    local rotation = given.rotation ~= nil and api.AsVector(3, where, 2, given.rotation, 'rotation')
        or api.Vector(3, 0, 0, 0)
    local width = api.Arg(where, 2, given.width, 'number', 'width')
    local height = api.Arg(where, 2, given.height, 'number', 'height')
    P.duiQuad(state.id, name, position.x, position.y, position.z, rotation.x, rotation.y,
        rotation.z, width, height)
    return true
end)

Dui:Method('Send', function(dui, data)
    local state = alive(dui, 'dui:Send')
    P.duiSend(state.id, P.sending(data, 'dui:Send'))
    return true
end)

Dui:Method('SetFocus', function(dui, focus, cursor)
    local where = 'dui:SetFocus'
    local state = alive(dui, where)
    focus = api.Arg(where, 1, focus, 'boolean', 'focus')
    cursor = api.Arg(where, 2, cursor, 'boolean?', 'cursor') == true
    P.duiFocus(state.id, focus, cursor)
    return true
end)

Dui:Method('HasFocus', function(dui)
    return P.duiHasFocus(alive(dui, 'dui:HasFocus').id)
end)

Dui:Method('SetOnPhone', function(dui, on)
    local where = 'dui:SetOnPhone'
    local state = alive(dui, where)
    P.duiPhone(state.id, api.Arg(where, 1, on, 'boolean', 'on'))
    return true
end)

Dui:Method('SetPhoneApp', function(dui, app)
    local where = 'dui:SetPhoneApp'
    local state = alive(dui, where)
    P.duiPhoneApp(state.id, api.Arg(where, 1, app, 'string?', 'app'))
    return true
end)

Dui:Method('OpenPhoneApp', function(dui)
    P.duiPhoneOpen(alive(dui, 'dui:OpenPhoneApp').id)
    return true
end)

-- A model's 64-bit key, from its name or the key itself.
local function modelKey(where, model)
    if type(model) == 'string' and model ~= '' then return Hash.Model(model) end
    if mathtype(model) == 'integer' and model ~= 0 then return model end
    api.Fail("%s: argument 1 (models) must be models' names or their 64-bit keys (Hash.Model(name)), not %s",
        where, tostring(model))
end

-- A game action by its name (`'INPUT_FRONTEND_ACCEPT'`, hashed as the game's control table names
-- it) or its 32-bit id.
local function action(where, index, value)
    if type(value) == 'string' and value ~= '' then return Hash.Of(value) end
    if mathtype(value) == 'integer' then return value & 0xFFFFFFFF end
    api.Fail("%s: argument %d (action) must be a game action's name ('INPUT_...') or its id, not %s",
        where, index, tostring(value))
end

Dui:Method('SetOnModelScreen', function(dui, models, given)
    local where = 'dui:SetOnModelScreen'
    local state = alive(dui, where)
    given = options(where, 2, given, { 'index', 'use', 'hold' })
    local used = api.Arg(where, 2, given.use, 'boolean?', 'use') == true
    local hold = {}
    for i, name in ipairs(api.Arg(where, 2, given.hold, 'table?', 'hold') or {}) do
        hold[i] = action(where, 2, name)
    end
    local index = api.Arg(where, 2, given.index, 'integer?', 'index')
    if index ~= nil and index < 0 then
        api.Fail('%s: options.index must be 0 or more, not %d', where, index)
    end
    local keys = {}
    if models ~= nil then
        if type(models) ~= 'table' then models = { models } end
        for i, model in ipairs(models) do keys[i] = modelKey(where, model) end
        if #keys == 0 then
            api.Fail('%s: argument 1 (models) names no model: give nil to give the screens back', where)
        end
    end
    return P.duiModelScreen(state.id, keys, index, used, hold)
end)

Dui:Method('WasActionPressed', function(dui, name)
    local where = 'dui:WasActionPressed'
    return P.duiActionPressed(alive(dui, where).id, action(where, 1, name))
end)

Dui:Method('GetModelScreen', function(dui)
    local state = alive(dui, 'dui:GetModelScreen')
    local entity, model, x, y, z, shown, used = P.duiModelScreenNow(state.id)
    if entity == nil then return nil end
    return {
        entity = P.inward({ ['romevi:handle'] = entity }),
        model = model,
        position = api.Vector(3, x, y, z),
        shown = shown,
        used = used,
    }
end)

Dui:Method('Delete', function(dui)
    local id = api.Data(dui).id
    if not live[id] then return false end
    live[id] = nil
    return P.duiDelete(id)
end)

Dui:ToString(function(dui)
    local state = api.Data(dui)
    return 'Dui ' .. state.id .. ' (' .. state.page .. ')'
end)

function P.duiGone(id)
    live[id] = nil
end
