local DAR = exports.dar_core:getSharedObject()
RegisterCommand('setjob', function(id, args)
    if not DAR.IsAdmin(id) then return end
    local player = DAR.GetPlayerFromId(tonumber(args[1]))
    if player then assert(player.setJob(args[2], tonumber(args[3])), 'invalid job or grade') end
end, true)
RegisterCommand('givemoney', function(id, args)
    if not DAR.IsAdmin(id) then return end
    local player = DAR.GetPlayerFromId(tonumber(args[1]))
    if player then assert(player.addAccountMoney(args[2] or 'cash', tonumber(args[3])), 'invalid amount or account') end
end, true)
RegisterCommand('tp', function(id, args)
    if not DAR.IsAdmin(id) then return end
    local target = tonumber(args[1])
    if not DAR.GetPlayerFromId(target) then return end
    local x, y, z = tonumber(args[2]), tonumber(args[3]), tonumber(args[4])
    assert(x and y and z and math.abs(x) <= 20000 and math.abs(y) <= 20000 and math.abs(z) <= 20000, 'invalid position')
    SetEntityCoords(GetPlayerPed(target), x, y, z)
end, true)
