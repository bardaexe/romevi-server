-- SPDX-License-Identifier: GPL-3.0-or-later
-- Original persistence bridge; upstream unlicensed source is not included.
local DAR = exports.dar_core:getSharedObject()
assert(exports['mysql-async']:getBackend() == 'sqlite', 'expected the Leonida storage adapter')
exports('getBackend', function() return 'dar_core/sqlite' end)
exports('getPlayerData', function(id)
    local player = DAR.GetPlayerFromId(id)
    return player and player.getData() or nil
end)
exports('savePlayer', function(id)
    local player = DAR.GetPlayerFromId(id)
    return player and player.commit(player.getData()) or false
end)
