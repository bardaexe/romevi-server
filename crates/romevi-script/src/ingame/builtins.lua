-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

-- ROME VI's own in-game functions (ingame/mod.rs). They run in a player's game like a resource's,
-- in the resource's Lua state there, with the in-game API, by these names. ingame/game.rs runs
-- this after the API's files, so that a resource's globals cannot stand in for the API's.
local Native, Thread, Timer, Hash, Key, Server = Native, Thread, Timer, Hash, Key, Server
local type, ipairs, tostring, error = type, ipairs, tostring, error
local Streaming, Entity, Player, Pad = Native.Streaming, Native.Entity, Native.Player, Native.Pad
local functions = {}

local function hash(value)
    if type(value) == 'string' then return Hash.Of(value) end
    return value
end

-- A model's 64-bit key (Hash.Model), not its 32-bit name hash.
local function model(value)
    if type(value) == 'string' then return Hash.Model(value) end
    return value
end

-- player:Preload({ models = {...}, animDicts = {...}, collision = Vector3, timeout = ms }):
-- request each, and finish when all of them are loaded. A model is the game's 64-bit model key
-- or its name; an animation dictionary is a name or its hash.
functions['romevi:preload'] = function(what)
    what = what or {}
    local started, timeout = Timer.Now(), what.timeout or 10000
    local models, dictionaries = {}, {}
    for i, name in ipairs(what.models or {}) do
        models[i] = model(name)
        if not Streaming.IS_MODEL_VALID(models[i]) then
            error(('model %s is not a model of this game'):format(tostring(name)), 0)
        end
        Streaming.REQUEST_MODEL(models[i], false)
    end
    for i, name in ipairs(what.animDicts or {}) do
        dictionaries[i] = hash(name)
        if not Streaming.DOES_ANIM_DICT_EXIST(dictionaries[i]) then
            error(('animation dictionary %s is not one of this game'):format(tostring(name)), 0)
        end
        Streaming.REQUEST_ANIM_DICT(dictionaries[i])
    end
    while true do
        local waiting
        for i = 1, #models do
            if not Streaming.HAS_MODEL_LOADED(models[i]) then
                Streaming.REQUEST_MODEL(models[i], false)
                waiting = 'model ' .. tostring(what.models[i])
            end
        end
        for i = 1, #dictionaries do
            if not Streaming.HAS_ANIM_DICT_LOADED(dictionaries[i]) then
                Streaming.REQUEST_ANIM_DICT(dictionaries[i])
                waiting = 'animation dictionary ' .. tostring(what.animDicts[i])
            end
        end
        if what.collision then
            Streaming.REQUEST_COLLISION_AT_COORD(what.collision)
            if not Entity.HAS_COLLISION_LOADED_AROUND_ENTITY(Player.PLAYER_PED_ID()) then
                waiting = 'collision'
            end
        end
        if not waiting then return true end
        if Timer.Now() - started > timeout then
            error(waiting .. ' did not load in time', 0)
        end
        Thread.Wait(0)
    end
end

-- Key.OnPressed and Key.OnReleased: report each press (true) and release (false) of the key.
-- Each press and release since the run's last frame is reported in the order it came; one over
-- the game's rate of reports waits for the next frame, so that none is lost.
functions['romevi:keys'] = function(mapping)
    local key = mapping.key
    local waiting, first, last = {}, 1, 0
    local function add(down)
        -- A key pressed and let go time and again faster than reports may go: the oldest go.
        if last - first >= 15 then
            waiting[first] = nil
            first = first + 1
        end
        last = last + 1
        waiting[last] = down
    end
    while true do
        local pressed, released = Key.WasPressed(key), Key.WasReleased(key)
        if pressed and released and Key.IsDown(key) then
            -- Let go, then pressed again.
            add(false)
            add(true)
        else
            if pressed then add(true) end
            if released then add(false) end
        end
        while first <= last and Server.Report(waiting[first]) do
            waiting[first] = nil
            first = first + 1
        end
        Thread.Wait(0)
    end
end

-- player:DisableControls(controls, pad): the controls (their hashes, or names hashed with
-- Hash.Of) do nothing, every frame, until the task is cancelled.
functions['romevi:controls'] = function(controls, pad)
    local list = {}
    for i, control in ipairs(controls or {}) do list[i] = hash(control) end
    pad = pad or 0
    while true do
        for i = 1, #list do Pad.DISABLE_CONTROL_ACTION(pad, list[i], true) end
        Thread.Wait(0)
    end
end

return functions
