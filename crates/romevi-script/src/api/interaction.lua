-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Interaction (3.32): a prompt of the game's own at a place, on an entity, a player, an area or
-- everything of a kind, with one option or several, that players press or hold. The server keeps
-- it (`P.ui`, `world/gameui/`): it sends each game what is near its player, asks an option's
-- `canInteract` (the internal hook CAN_INTERACT) and decides whether a use counts before the
-- option's `action` (ACTION) and Interaction.OnUsed.
--
-- An interaction is its resource's: another resource's are not in Get or All, and its hook
-- hears only its own. Its private state is { id, target, on, settings, options, made, radius }:
-- `on` as the server takes it, `options` in their order, `made` how many it was ever given. An
-- option's state has what the server is sent and `view`, the one table scripts are given for it:
-- its functions and its data are read from there and never leave the resource.
local api, P = ...
local type, mathtype, ipairs, pairs, next, sort = type, math.type, ipairs, pairs, next, table.sort
local insert, remove, tostring, print, xpcall = table.insert, table.remove, tostring, print, P.xpcall
local traceback = P.traceback

local Interaction = api.Class('Interaction', { var = 'interaction' })
local mine = {}      -- id -> Interaction, this resource's
local inAreas = {}   -- area id -> { interaction id -> true }

local MAX_LABEL, MAX_DESCRIPTION, MAX_ID, MIN_HOLD, MAX_HOLD = 60, 120, 64, 200, 10000
local MIN_RADIUS, MAX_RADIUS = 0.5, 10.0
local MAX_OPTIONS = 32
-- How near a player must be when an option does not say: a vehicle's place is its middle.
local RADIUS, VEHICLE_RADIUS = 1.5, 3.0
-- What an interaction with several options is called when its script gives it no label.
local LIST_LABEL = 'Interact'
local CAN_INTERACT, ACTION = 'romevi:canInteract', 'romevi:interactionAction'

local function ui(where)
    local found = P.ui
    if not found then api.Fail('%s: interactions need the server', where) end
    return found
end

-- The middle of an area, for the server: who is in it is the area's to say.
local function middle(area)
    local shape = area:GetShape()
    if shape.center then return { shape.center:Unpack() } end
    local floor = shape.floor > -math.huge and shape.floor or 0.0
    return { shape.corners[1].x, shape.corners[1].y, floor }
end

-- What it is on, as the server takes it and as GetTarget gives it back.
local function target(where, value, offset)
    if api.Is(value, 'Player') then
        return { player = { id = value.Id, offset = offset } }, value
    end
    if api.Is(value, 'Vehicle') or api.Is(value, 'Ped') or api.Is(value, 'Object') then
        return { entity = { id = api.Data(value).id, offset = offset } }, value
    end
    if api.Is(value, 'Area') then
        if api.Public('Area').Get(value.Id) ~= value then api.Fail('%s: argument 1 (target): the area was deleted', where) end
        return { area = middle(value) }, value
    end
    if api.Is(value, 'Vector3') or api.Is(value, 'Vector4') or (type(value) == 'table' and not api.ClassOf(value)) then
        local x, y, z = api.Position(where, 1, value, 'target')
        return { position = { x, y, z } }, api.Vector(3, x, y, z)
    end
    api.Fail('%s: argument 1 (target) must be a Vector3, a Vehicle, a Ped, an Object, a Player or an Area, not %s',
        where, api.ClassOf(value) or type(value))
end

-- Each check takes the argument's number and what its error calls the value.
local function words(where, index, value, name, least, most)
    api.Arg(where, index, value, 'string', name)
    if #value < least or #value > most then
        api.Fail('%s: argument %d (%s) must be %d to %d bytes, not %d', where, index, name, least, most, #value)
    end
    return value
end

local function label(where, index, value, name)
    return words(where, index, value, name or 'label', 1, MAX_LABEL)
end

local function hold(where, index, value, name)
    name = name or 'hold'
    value = api.Arg(where, index, value, 'integer?', name) or 0
    if value ~= 0 and (value < MIN_HOLD or value > MAX_HOLD) then
        api.Fail('%s: argument %d (%s) must be 0 or %d to %d milliseconds, not %d', where, index, name, MIN_HOLD,
            MAX_HOLD, value)
    end
    return value
end

local function radius(where, index, value, name)
    return api.Number(where, index, value, MIN_RADIUS, MAX_RADIUS, name or 'radius')
end

-- A player, a list of players, or nil: the ids.
local function players(where, index, value, name)
    name = name or 'players'
    if value == nil then return nil end
    if api.Is(value, 'Player') then return { value.Id } end
    if type(value) ~= 'table' or api.ClassOf(value) then
        api.Fail('%s: argument %d (%s) must be a Player or a list of players, not %s', where, index, name,
            api.ClassOf(value) or type(value))
    end
    local ids = {}
    for i, player in ipairs(value) do
        ids[i] = api.Arg(where, index, player, 'Player', name).Id
    end
    return ids
end

local function bucket(where, index, value)
    if value == nil then return nil end
    if api.Is(value, 'Bucket') then return value.Id end
    value = api.Arg(where, index, value, 'integer', 'bucket')
    if value < 0 then api.Fail('%s: argument %d (bucket) must be 0 or more, not %d', where, index, value) end
    return value
end

-- Options -------------------------------------------------------------------------------------

local OPTION_KEYS = {
    'id', 'label', 'description', 'canInteract', 'action', 'data', 'hold', 'radius', 'enabled', 'visibleTo', 'onFoot',
}
local SETTING_KEYS = { 'label', 'offset', 'facing', 'bucket', 'enabled', 'visibleTo' }

local function set(...)
    local found = {}
    for _, list in ipairs({ ... }) do
        for _, key in ipairs(list) do found[key] = true end
    end
    return found
end

local IS_OPTION, IS_SETTING, IS_EITHER = set(OPTION_KEYS), set(SETTING_KEYS), set(OPTION_KEYS, SETTING_KEYS)

local function known(what, value, keys, names)
    for key in pairs(value) do
        if not keys[key] then api.Unknown(what, key, names) end
    end
end

-- A function a script gives; false takes the one it had away.
local function callback(where, index, value, name)
    if value == false then return nil end
    return api.Arg(where, index, value, 'function?', name)
end

local function plain(where, index, value, name)
    if type(value) ~= 'table' or api.ClassOf(value) then
        api.Fail('%s: argument %d (%s) must be a table, not %s', where, index, name, api.ClassOf(value) or type(value))
    end
    return value
end

-- How each key of an option is checked: (where, index, value, name) -> the value kept.
local CHECKS = {
    label = label,
    description = function(where, index, value, name) return words(where, index, value, name, 0, MAX_DESCRIPTION) end,
    hold = hold,
    radius = radius,
    enabled = function(where, index, value, name) return api.Arg(where, index, value, 'boolean', name) end,
    onFoot = function(where, index, value, name) return api.Arg(where, index, value, 'boolean', name) end,
    visibleTo = function(where, index, value, name)
        if value == false then return nil end
        return players(where, index, value, name)
    end,
    canInteract = callback,
    action = callback,
    data = plain,
}
-- What of an option only its resource has: read from `view`, where a script may change it too.
local KEPT_HERE = { canInteract = true, action = true, data = true }

-- Put `values` into `option`, checked first: a bad one changes nothing.
local function take(where, index, name, option, values)
    local checked = {}
    for key, value in pairs(values) do
        if CHECKS[key] then checked[key] = CHECKS[key](where, index, value, name .. '.' .. key) end
    end
    for key, value in pairs(values) do
        if CHECKS[key] then
            if not KEPT_HERE[key] then option[key] = checked[key] end
            if key == 'visibleTo' then option.view[key] = value or nil else option.view[key] = checked[key] end
        end
    end
end

local function find(state, id)
    for place, option in ipairs(state.options) do
        if option.id == id then return option, place end
    end
    return nil
end

local function optionId(where, index, value, name)
    if type(value) == 'string' then return words(where, index, value, name, 1, MAX_ID) end
    if mathtype(value) ~= 'integer' then
        api.Fail('%s: argument %d (%s) must be a string or a whole number, not %s', where, index, name,
            api.ClassOf(value) or type(value))
    end
    return value
end

-- A new option of `state` from what the script wrote, last in its list.
local function add(where, index, name, state, values)
    if #state.options >= MAX_OPTIONS then
        api.Fail('%s: an interaction has at most %d options', where, MAX_OPTIONS)
    end
    state.made = state.made + 1
    local id = values.id
    if id == nil then
        id = 'option' .. state.made
        while find(state, id) do id = id .. '_' end
    else
        id = optionId(where, index, id, name .. '.id')
        if find(state, id) then
            api.Fail("%s: argument %d (%s.id): the interaction has an option '%s' already", where, index, name, tostring(id))
        end
    end
    if values.label == nil then label(where, index, nil, name .. '.label') end
    local option = {
        key = state.made, id = id, description = '', hold = 0, radius = state.radius, enabled = true, onFoot = true,
        view = { id = id, description = '', hold = 0, radius = state.radius, enabled = true, onFoot = true, data = {} },
    }
    take(where, index, name, option, values)
    insert(state.options, option)
    return option
end

-- Asked and run by the server: an option by its key, for a player, on what it is on.
local listening = false

local function used(id, player, at, key, entity, other)
    local interaction, who = mine[id], api.Player(player)
    if interaction == nil or who == nil then return nil end
    local state = api.Data(interaction)
    for _, option in ipairs(state.options) do
        if option.key == key then
            local on = state.target
            if entity then
                on = api.Entity(entity)
            elseif other then
                on = api.Player(other)
            elseif state.on.model then
                on = at and api.Vector(3, at[1], at[2], at[3])
            end
            return interaction, who, option.view, on
        end
    end
    return nil
end

local function canInteract(...)
    -- Its answer is needed now: api.Wait says so (class.lua).
    P.handling.answers = true
    local interaction, who, option, on = used(...)
    if interaction == nil then return false end
    if option.canInteract == nil then return true end
    return option.canInteract(who, interaction, option, on) == true
end

local function run(...)
    local interaction, who, option, on = used(...)
    if interaction == nil or option.action == nil then return end
    local handling = P.handling
    local ok, why = xpcall(option.action, function(why)
        if type(why) ~= 'string' then why = tostring(why) end
        -- Until it first waits the server names the option itself.
        if P.handling == handling then return why .. '\n' .. traceback() end
        return ("interaction %d, option '%s': %s"):format(interaction.Id, tostring(option.id), why)
    end, who, interaction, option, on)
    if not ok then error(why, 0) end
end

local function listen(option)
    if listening or not (option.view.canInteract or option.view.action) then return end
    listening = true
    api.Listen(CAN_INTERACT, canInteract)
    api.Listen(ACTION, run)
    P.hooks[CAN_INTERACT].asks = true
    P.hooks[CAN_INTERACT].nowait = true
end

-- Making one ----------------------------------------------------------------------------------

local function send(state)
    local settings, options = state.settings, {}
    for i, option in ipairs(state.options) do
        options[i] = {
            key = option.key, id = tostring(option.id), label = option.label, description = option.description,
            hold = option.hold, radius = option.radius, enabled = option.enabled, visibleTo = option.visibleTo,
            onFoot = option.onFoot, asks = option.view.canInteract ~= nil,
        }
    end
    return {
        on = state.on, label = settings.label, titled = settings.label ~= LIST_LABEL, options = options,
        enabled = settings.enabled, visibleTo = settings.visibleTo, bucket = settings.bucket, facing = settings.facing,
    }
end

-- The former form, one table for the option and the settings: taken apart, with one hint.
local hinted = false

local function former(options, settings)
    if not hinted then
        hinted = true
        print("a hint: Interaction options are a list now. Write { { id = 'my_option', label = '...' } } in place of "
            .. "{ label = '...' }, and offset, facing and bucket in a third table. The former form still works")
    end
    local option, rest = {}, {}
    for key, value in pairs(settings) do rest[key] = value end
    for key, value in pairs(options) do
        if IS_SETTING[key] and key ~= 'label' then rest[key] = value else option[key] = value end
    end
    return { option }, rest
end

local function settingsOf(where, name, given)
    local offset = { 0.0, 0.0, 0.0 }
    if given.offset ~= nil then
        local v = api.AsVector(3, where, 3, given.offset, 'offset')
        offset = { v.x, v.y, v.z }
    end
    return {
        label = given.label == nil and LIST_LABEL or label(where, 3, given.label, name .. '.label'),
        enabled = api.Arg(where, 3, given.enabled, 'boolean?', 'enabled') ~= false,
        visibleTo = players(where, 3, given.visibleTo, 'visibleTo'),
        bucket = bucket(where, 3, given.bucket),
        facing = api.Arg(where, 3, given.facing, 'boolean?', 'facing') ~= false,
    }, offset
end

-- A new interaction from its target (`targetOf(where, value, offset)`'s results), its options and
-- its settings.
local function create(where, value, options, settings, targetOf)
    plain(where, 2, options, 'options')
    settings = settings == nil and {} or plain(where, 3, settings, 'settings')
    known('An interaction setting', settings, IS_SETTING, SETTING_KEYS)
    if options[1] == nil and next(options) ~= nil then
        known('An interaction option', options, IS_EITHER, OPTION_KEYS)
        options, settings = former(options, settings)
    end
    api.WholeList(where, 'options', options)
    local rest, offset = settingsOf(where, 'settings', settings)
    local on, shown = targetOf(where, value, offset)
    local state = {
        target = shown, on = on, settings = rest, options = {}, made = 0,
        radius = on.every and on.every.kind == 'Vehicle' and VEHICLE_RADIUS or RADIUS,
    }
    for key, option in pairs(options) do
        if mathtype(key) ~= 'integer' then
            api.Fail("%s: argument 2 (options) is a list of options; '%s' belongs in one of them, or in the third argument",
                where, tostring(key))
        end
        plain(where, 2, option, ('options[%d]'):format(key))
        known('An interaction option', option, IS_OPTION, OPTION_KEYS)
    end
    for i, option in ipairs(options) do add(where, 2, ('options[%d]'):format(i), state, option) end
    local id, why = ui(where).interactionCreate(send(state))
    if not id then
        if why == 'limit' then
            api.Fail('%s: the server or this resource is at its interaction limit (interaction_limit, interaction_resource_limit)', where)
        end
        api.Fail('%s: %s', where, why)
    end
    state.id = id
    local interaction = Interaction:New(state)
    mine[id] = interaction
    for _, option in ipairs(state.options) do listen(option) end
    return interaction
end

-- Who is in an area with an interaction, told to the server as they come and go.
local followed = false

local function crossed(area, player, inside)
    for id in pairs(inAreas[area.Id] or {}) do ui('Interaction').interactionInArea(id, player.Id, inside) end
end

local function follow(interaction, area)
    if not followed then
        followed = true
        api.Listen('Area.OnEntered', function(entered, player) crossed(entered, player, true) end)
        api.Listen('Area.OnLeft', function(left, player) crossed(left, player, false) end)
    end
    inAreas[area.Id] = inAreas[area.Id] or {}
    inAreas[area.Id][interaction.Id] = true
    for _, player in ipairs(area:GetPlayers()) do
        ui('Interaction').interactionInArea(interaction.Id, player.Id, true)
    end
end

-- An area takes its interactions along.
local areaDeleted = api.AreaDeleted
function api.AreaDeleted(area)
    if areaDeleted then areaDeleted(area) end
    local ids = inAreas[area.Id] or {}
    inAreas[area.Id] = nil
    for id in pairs(ids) do
        mine[id] = nil
        ui('area:Delete').interactionDelete(id)
    end
end

Interaction:Function('Create', function(value, options, settings)
    local interaction = create('Interaction.Create', value, options, settings, target)
    if api.Is(value, 'Area') then follow(interaction, value) end
    return interaction
end)

Interaction:Function('CreateOnModel', function(model, options, settings)
    return create('Interaction.CreateOnModel', model, options, settings, function(where, value, offset)
        local key = api.Model(where, 1, value)
        return { model = { model = key, offset = offset } }, key
    end)
end)

local EVERY = { Vehicle = true, Ped = true, Object = true, Player = true }

Interaction:Function('CreateOnEvery', function(kind, options, settings)
    return create('Interaction.CreateOnEvery', kind, options, settings, function(where, value, offset)
        if not EVERY[value] then
            api.Fail("%s: argument 1 (kind) must be 'Vehicle', 'Ped', 'Object' or 'Player', not %s", where, tostring(value))
        end
        return { every = { kind = value, offset = offset } }, value
    end)
end)

-- Whether the server still has it (it goes with its entity, its player or its resource).
local function present(self)
    local state = api.Data(self)
    if mine[state.id] ~= self then return false end
    if ui('Interaction').interactionExists(state.id) then return true end
    mine[state.id] = nil
    return false
end

Interaction:Function('Get', function(id)
    local found = mine[api.Arg('Interaction.Get', 1, id, 'integer', 'id')]
    if found and present(found) then return found end
    return nil
end)

Interaction:Function('All', function()
    local ids = {}
    for id, interaction in pairs(mine) do
        if present(interaction) then ids[#ids + 1] = id end
    end
    sort(ids)
    local list = {}
    for i, id in ipairs(ids) do list[i] = mine[id] end
    return list
end)

Interaction:Property('Id', function(self) return api.Data(self).id end)

-- The server is given it as it is now; false when it is gone.
local function changed(self)
    if not present(self) then return false end
    local state = api.Data(self)
    return ui('Interaction').interactionUpdate(state.id, send(state))
end

-- Change one of its settings; false when it is gone.
local function change(self, key, value)
    if not present(self) then return false end
    api.Data(self).settings[key] = value
    return changed(self)
end

-- Change one thing of every option; false when it is gone.
local function changeAll(self, key, value)
    if not present(self) then return false end
    for _, option in ipairs(api.Data(self).options) do option[key], option.view[key] = value, value end
    return changed(self)
end

-- One thing of its first option.
local function first(self, key)
    local option = api.Data(self).options[1]
    return option and option[key]
end

Interaction:Method('GetOptions', function(self)
    local list = {}
    for i, option in ipairs(api.Data(self).options) do list[i] = option.view end
    return list
end)

Interaction:Method('GetOption', function(self, id)
    local option = find(api.Data(self), id)
    return option and option.view
end)

Interaction:Method('AddOption', function(self, values)
    local where = 'interaction:AddOption'
    plain(where, 1, values, 'option')
    known('An interaction option', values, IS_OPTION, OPTION_KEYS)
    if not present(self) then return nil end
    local option = add(where, 1, 'option', api.Data(self), values)
    listen(option)
    changed(self)
    return option.view
end)

Interaction:Method('SetOption', function(self, id, values)
    local where = 'interaction:SetOption'
    local state = api.Data(self)
    local option = find(state, id)
    if option == nil then api.Fail("%s: the interaction has no option '%s'", where, tostring(id)) end
    plain(where, 2, values, 'changes')
    known('A change to an interaction option', values, CHECKS, OPTION_KEYS)
    if not present(self) then return false end
    take(where, 2, 'changes', option, values)
    listen(option)
    if values.canInteract ~= nil then ui(where).interactionAskAgain(state.id, nil, option.key) end
    return changed(self)
end)

Interaction:Method('RemoveOption', function(self, id)
    local state = api.Data(self)
    local option, place = find(state, id)
    if option == nil or not present(self) then return false end
    remove(state.options, place)
    return changed(self)
end)

Interaction:Method('Refresh', function(self, player)
    local where = 'interaction:Refresh'
    api.Arg(where, 1, player, 'Player?', 'player')
    if not present(self) then return false end
    return ui(where).interactionAskAgain(api.Data(self).id, player and player.Id, nil)
end)

Interaction:Method('GetTarget', function(self) return api.Data(self).target end)

Interaction:Method('GetPosition', function(self)
    if not present(self) then return nil end
    local at = ui('interaction:GetPosition').interactionPosition(api.Data(self).id)
    if at == nil then return nil end
    return api.Vector(3, at[1], at[2], at[3])
end)

Interaction:Method('SetPosition', function(self, position)
    local where = 'interaction:SetPosition'
    local x, y, z = api.Position(where, 1, position)
    local state = api.Data(self)
    if not state.on.position then
        api.Fail('%s: only an interaction at a place moves; this one is on %s', where,
            state.on.every and 'every ' .. state.target or tostring(state.target))
    end
    if not present(self) then return false end
    state.on = { position = { x, y, z } }
    state.target = api.Vector(3, x, y, z)
    return ui(where).interactionUpdate(state.id, send(state))
end)

-- Its words: its one option's, or the title of several.
Interaction:Method('GetLabel', function(self)
    local state = api.Data(self)
    return #state.options == 1 and state.options[1].label or state.settings.label
end)
Interaction:Method('SetLabel', function(self, text)
    text = label('interaction:SetLabel', 1, text)
    if #api.Data(self).options == 1 then return changeAll(self, 'label', text) end
    return change(self, 'label', text)
end)

Interaction:Method('SetLabelFor', function(self, player, text)
    local where = 'interaction:SetLabelFor'
    api.Arg(where, 1, player, 'Player', 'player')
    if text ~= nil then text = label(where, 2, text) end
    if not present(self) then return false end
    return ui(where).interactionLabelFor(api.Data(self).id, player.Id, text)
end)

Interaction:Method('GetHold', function(self) return first(self, 'hold') or 0 end)
Interaction:Method('SetHold', function(self, ms)
    return changeAll(self, 'hold', hold('interaction:SetHold', 1, ms))
end)

Interaction:Method('GetRadius', function(self) return first(self, 'radius') or api.Data(self).radius end)
Interaction:Method('SetRadius', function(self, metres)
    return changeAll(self, 'radius', radius('interaction:SetRadius', 1, metres))
end)

Interaction:Method('IsEnabled', function(self) return api.Data(self).settings.enabled end)
Interaction:Method('SetEnabled', function(self, enabled)
    return change(self, 'enabled', api.Arg('interaction:SetEnabled', 1, enabled, 'boolean', 'enabled'))
end)

Interaction:Method('SetEnabledFor', function(self, player, enabled)
    local where = 'interaction:SetEnabledFor'
    api.Arg(where, 1, player, 'Player', 'player')
    enabled = api.Arg(where, 2, enabled, 'boolean?', 'enabled')
    if not present(self) then return false end
    return ui(where).interactionEnableFor(api.Data(self).id, player.Id, enabled)
end)

Interaction:Method('GetVisibleTo', function(self)
    local ids = api.Data(self).settings.visibleTo
    if ids == nil then return nil end
    local list = {}
    for _, id in ipairs(ids) do
        local player = api.Player(id)
        if player then list[#list + 1] = player end
    end
    return list
end)
Interaction:Method('SetVisibleTo', function(self, list)
    return change(self, 'visibleTo', players('interaction:SetVisibleTo', 1, list))
end)

Interaction:Method('GetBucket', function(self) return api.Data(self).settings.bucket end)
Interaction:Method('SetBucket', function(self, value)
    return change(self, 'bucket', bucket('interaction:SetBucket', 1, value))
end)

Interaction:Method('Delete', function(self)
    if not present(self) then return false end
    local id = api.Data(self).id
    mine[id] = nil
    for _, ids in pairs(inAreas) do ids[id] = nil end
    return ui('interaction:Delete').interactionDelete(id)
end)

Interaction:Hook('OnUsed', { from = function(id, player, at, ...)
    local interaction, who, option, on = used(id, player, at, ...)
    if interaction == nil then return end
    return interaction, who, api.Vector(3, at[1], at[2], at[3]), option, on
end })

Interaction:ToString(function(self) return 'Interaction ' .. api.Data(self).id end)
