-- ROME VI's own in-game functions. They run in a player's game like a resource's, in the
-- resource's Lua state there, by these names (ingame/mod.rs).
local functions = {}

local function key_of(value)
    if type(value) == 'string' then return GetHashKey(value) end
    return value
end

-- A model's 64-bit key (GetModelKey), not its 32-bit name hash.
local function model_of(value)
    if type(value) == 'string' then return GetModelKey(value) end
    return value
end

-- Preload(player, { models = {...}, animDicts = {...}, collision = vector3(...), timeout = ms }):
-- request each, and finish when all of them are loaded. A model is the game's 64-bit model key
-- or its name (GetModelKey); an animation dictionary is a name or its hash.
functions['romevi:preload'] = function(what)
    what = what or {}
    local started, timeout = GetGameTimer(), what.timeout or 10000
    local models, dictionaries = {}, {}
    for i, model in ipairs(what.models or {}) do
        models[i] = model_of(model)
        if not IS_MODEL_VALID(models[i]) then
            error(('model %s is not a model of this game'):format(tostring(model)), 0)
        end
        REQUEST_MODEL(models[i], false)
    end
    for i, dictionary in ipairs(what.animDicts or {}) do
        dictionaries[i] = key_of(dictionary)
        if not DOES_ANIM_DICT_EXIST(dictionaries[i]) then
            error(('animation dictionary %s is not one of this game'):format(tostring(dictionary)), 0)
        end
        REQUEST_ANIM_DICT(dictionaries[i])
    end
    while true do
        local waiting
        for i = 1, #models do
            if not HAS_MODEL_LOADED(models[i]) then
                REQUEST_MODEL(models[i], false)
                waiting = 'model ' .. tostring(what.models[i])
            end
        end
        for i = 1, #dictionaries do
            if not HAS_ANIM_DICT_LOADED(dictionaries[i]) then
                REQUEST_ANIM_DICT(dictionaries[i])
                waiting = 'animation dictionary ' .. tostring(what.animDicts[i])
            end
        end
        if what.collision then
            REQUEST_COLLISION_AT_COORD(what.collision)
            if not HAS_COLLISION_LOADED_AROUND_ENTITY(PLAYER_PED_ID()) then
                waiting = 'collision'
            end
        end
        if not waiting then return true end
        if GetGameTimer() - started > timeout then
            error(waiting .. ' did not load in time', 0)
        end
        Wait(0)
    end
end

-- RegisterKeyMapping: report each press (true) and release (false) of the key.
functions['romevi:keys'] = function(mapping)
    local key = mapping.key
    while true do
        if IsKeyJustPressed(key) then Report(true) end
        if IsKeyJustReleased(key) then Report(false) end
        Wait(0)
    end
end

-- DisableControls(player, controls, pad): the controls (their hashes, or names hashed with
-- GetHashKey) do nothing, every frame, until the task is cancelled.
functions['romevi:controls'] = function(controls, pad)
    local list = {}
    for i, control in ipairs(controls or {}) do list[i] = key_of(control) end
    pad = pad or 0
    while true do
        for i = 1, #list do DISABLE_CONTROL_ACTION(pad, list[i], true) end
        Wait(0)
    end
end

return functions
