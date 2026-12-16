-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Streets (3.12): the game's own traffic and pedestrians, which each player's game proposes to
-- share. A model kept out is refused for every game; a proposal is put to Streets.OnProposed
-- only while a resource has a handler.
local api, P = ...
local type = type

local Streets = api.Group('Streets')

Streets:Function('SetModelAllowed', function(model, allowed)
    local where = 'Streets.SetModelAllowed'
    local key
    if type(model) == 'string' and model ~= '' then
        key = P.modelKey(model)
    elseif math.type(model) == 'integer' and model ~= 0 then
        key = model
    else
        api.Fail("%s: argument 1 (model) must be a model's name or its 64-bit key (Hash.Model(name)), not %s",
            where, model == nil and 'nothing' or tostring(model))
    end
    api.Arg(where, 2, allowed, 'boolean', 'allowed')
    if not P.streetModel then return true end
    return P.streetModel(key, allowed)
end)

Streets:Hook('OnProposed', { asks = true, from = function(id, proposal)
    local player = api.Player(id)
    if not player or type(proposal) ~= 'table' then return end
    local at = proposal.position
    local position
    if type(at) == 'table' and type(at[1]) == 'number' then
        position = api.Vector(3, at[1], at[2], at[3])
    end
    local seat = proposal.seat
    if math.type(seat) ~= 'integer' then seat = nil end
    local parked
    if proposal.kind == 'vehicle' then parked = proposal.parked == true end
    return player, { model = proposal.model, kind = proposal.kind, position = position,
        parked = parked, seat = seat }
end })
