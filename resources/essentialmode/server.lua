-- SPDX-License-Identifier: GPL-3.0-or-later
-- Original bridge; does not embed EssentialMode's AGPL runtime or login system.
local DAR = exports.dar_core:getSharedObject()
local ES = {}
function ES.GetPlayerFromId(id) return DAR.GetPlayerFromId(id) end
function ES.GetPlayers() return DAR.GetPlayers() end
function ES.GetPlayerFromIdentifier(identifier)
    for _, id in ipairs(DAR.GetPlayers()) do
        local player = DAR.GetPlayerFromId(id)
        if player.getIdentifier() == identifier then return player end
    end
end
function ES.GetGroup(id) return DAR.IsAdmin(id) and 'admin' or 'user' end
exports('getSharedObject', function() return ES end)
exports('getPlayerFromId', ES.GetPlayerFromId)
exports('getPlayers', ES.GetPlayers)
