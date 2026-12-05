DAR = { PlayerData = {} }
local pending, sequence = {}, 0
function DAR.GetPlayerData() return json.decode(json.encode(DAR.PlayerData)) end
function DAR.TriggerServerCallback(name, callback, ...)
    assert(type(name) == 'string' and type(callback) == 'function')
    sequence = sequence % 1000000000 + 1
    local request = sequence
    pending[request] = callback
    TriggerServerEvent('dar:request', request, name, { ... })
    SetTimeout(15000, function()
        if pending[request] then
            local handler = pending[request]
            pending[request] = nil
            handler(false, 'timeout')
        end
    end)
end
RegisterNetEvent('dar:response', function(request, ...)
    local handler = pending[request]
    if handler then pending[request] = nil; handler(...) end
end)
RegisterNetEvent('dar:playerData', function(data)
    DAR.PlayerData = data
    TriggerEvent('dar:playerLoaded', data)
end)
CreateThread(function()
    DAR.TriggerServerCallback('dar:getPlayerData', function(ok, data) if ok then DAR.PlayerData = data end end)
end)
exports('getSharedObject', function() return DAR end)
