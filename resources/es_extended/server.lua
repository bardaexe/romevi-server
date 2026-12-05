-- SPDX-License-Identifier: GPL-3.0-or-later
-- ESX API adaptation for Leonida. See COMPATIBILITY.md and upstream LICENSE.
assert(GetGameMode() == 'free-roam', 'es_extended requires a Roleplay/free-roam server')
local DAR = exports.dar_core:getSharedObject()
local config = DAR.GetConfig()
local callbacks, usable, sessions = {}, {}, {}
local ESX = { Version='leonida-compat-0.1.0', Backend='dar_core/sqlite' }
ESX.Items, ESX.Jobs = DAR.Copy(config.Items), DAR.Copy(config.Jobs)

local function accountName(name) return name == 'money' and 'cash' or name end
local function sortedKeys(values)
    local keys = {}
    for key in pairs(values) do keys[#keys+1] = key end
    table.sort(keys)
    return keys
end
local function jobData(job)
    local result = DAR.Copy(job)
    local definition = config.Jobs[job.name]
    local grade = definition and definition.grades[tostring(job.grade)]
    result.label = definition and definition.label or job.name
    result.grade_name = tostring(job.grade)
    result.grade_label = grade and grade.label or tostring(job.grade)
    result.grade_salary = grade and grade.salary or 0
    return result
end
local function playerData(player)
    local data = player.getData()
    data.identifier, data.source, data.money = player.getIdentifier(), player.source, player.getMoney()
    data.accounts, data.inventory = {}, {}
    for _, name in ipairs({'cash','bank'}) do
        local account = player.getAccount(name)
        account.label = name == 'cash' and 'Cash' or 'Bank'
        data.accounts[#data.accounts+1] = account
    end
    for _, name in ipairs(sortedKeys(config.Items)) do
        local item = player.getInventoryItem(name)
        item.usable, item.canRemove = usable[name] ~= nil, true
        -- Weight-based capacity replaces legacy per-item limits.
        item.limit = -1
        data.inventory[#data.inventory+1] = item
    end
    data.job = jobData(player.getJob())
    return data
end
local function wrap(player)
    local id, identifier = player.source, player.getIdentifier()
    local result = playerData(player)
    local function current()
        local found = DAR.GetPlayerFromId(id)
        assert(found and found.getIdentifier() == identifier, 'character is no longer active')
        return found
    end
    function result.getIdentifier() return current().getIdentifier() end
    function result.getName() return current().getName() end
    function result.getMoney() return current().getMoney() end
    function result.getAccount(name)
        local account = current().getAccount(accountName(name))
        if account then account.label = account.name == 'cash' and 'Cash' or 'Bank' end
        return account
    end
    function result.getAccounts() return playerData(current()).accounts end
    function result.getInventory() return playerData(current()).inventory end
    function result.getInventoryItem(name)
        local item = current().getInventoryItem(name)
        if item then item.usable, item.canRemove, item.limit = usable[name] ~= nil, true, -1 end
        return item
    end
    function result.getJob() return jobData(current().getJob()) end
    function result.getData() return playerData(current()) end
    function result.getWeight() return current().getWeight() end
    function result.getMaxWeight() return config.MaxWeight end
    function result.getGroup() current(); return DAR.IsAdmin(id) and 'admin' or 'user' end
    function result.getCoords() current(); return GetEntityCoords(GetPlayerPed(id)) end
    function result.setCoords(coords)
        current()
        assert(type(coords) == 'table', 'coordinates required')
        SetEntityCoords(GetPlayerPed(id), coords.x, coords.y, coords.z)
    end
    function result.setAccountMoney(name, amount)
        local p = current()
        name = accountName(name)
        local account = p.getAccount(name)
        return account ~= nil and DAR.Integer(amount, config.MaxBalance) and p.changeAccountMoney(name, amount-account.money) or false
    end
    function result.addAccountMoney(name, amount) return current().addAccountMoney(accountName(name),amount) end
    function result.removeAccountMoney(name, amount) return current().removeAccountMoney(accountName(name),amount) end
    function result.setMoney(amount) return result.setAccountMoney('cash',amount) end
    function result.addMoney(amount) return current().addMoney(amount) end
    function result.removeMoney(amount) return current().removeMoney(amount) end
    function result.addInventoryItem(name, count) return current().addInventoryItem(name,count) end
    function result.removeInventoryItem(name, count) return current().removeInventoryItem(name,count) end
    function result.canCarryItem(name, count) return current().canCarryItem(name,count) end
    function result.setInventoryItem(name, count)
        local p = current()
        local item = p.getInventoryItem(name)
        return item ~= nil and DAR.Integer(count,1000000) and p.changeInventoryItem(name,count-item.count) or false
    end
    function result.setJob(name, grade) return current().setJob(name,grade) end
    function result.setDuty(duty) return current().setDuty(duty) end
    function result.triggerEvent(name, ...)
        current()
        assert(type(name) == 'string', 'event name required')
        TriggerClientEvent(name,id,...)
    end
    return result
end
function ESX.GetPlayers() return DAR.GetPlayers() end
function ESX.GetPlayerFromId(id)
    local player = DAR.GetPlayerFromId(id)
    return player and wrap(player) or nil
end
function ESX.GetPlayerFromIdentifier(identifier)
    for _, id in ipairs(DAR.GetPlayers()) do
        local player = DAR.GetPlayerFromId(id)
        if player.getIdentifier() == identifier then return wrap(player) end
    end
end
function ESX.DoesJobExist(name, grade)
    return type(name) == 'string' and DAR.Integer(grade,1000) and config.Jobs[name] ~= nil and config.Jobs[name].grades[tostring(grade)] ~= nil
end
function ESX.GetItemLabel(name) return config.Items[name] and config.Items[name].label or nil end
function ESX.RegisterUsableItem(name, handler)
    assert(type(name) == 'string' and config.Items[name] and type(handler) == 'function', 'configured item and handler required')
    usable[name] = handler
end
function ESX.UseItem(id, name)
    local player = DAR.GetPlayerFromId(id)
    local item = player and player.getInventoryItem(name)
    if not item or item.count < 1 or not usable[name] then return false end
    usable[name](id)
    return true
end
function ESX.SavePlayer(player, callback)
    assert(type(player) == 'table' and type(player.source) == 'number', 'player required')
    local current = DAR.GetPlayerFromId(player.source)
    local ok = current ~= nil and current.getIdentifier() == player.identifier and current.commit(current.getData()) or false
    if callback then callback(ok) end
    return ok
end
function ESX.SavePlayers(callback)
    for _, id in ipairs(DAR.GetPlayers()) do
        local player = DAR.GetPlayerFromId(id)
        player.commit(player.getData())
    end
    if callback then callback(true) end
    return true
end
function ESX.RegisterServerCallback(name, handler)
    assert(type(name) == 'string' and #name <= 128 and type(handler) == 'function', 'callback name and handler required')
    if callbacks[name] == nil then
        local count = 0
        for _ in pairs(callbacks) do count = count + 1 end
        assert(count < 128, 'callback limit')
    end
    callbacks[name] = handler
end
function ESX.TriggerServerCallback(name, requestId, id, callback, ...)
    local handler = callbacks[name]
    if not handler or not DAR.GetPlayerFromId(id) then callback(false,'unknown callback or character'); return end
    local answered = false
    handler(id,function(...)
        if answered then return end
        answered = true
        callback(...)
    end,...)
end
RegisterNetEvent('esx:triggerServerCallback',function(name,requestId,...)
    local id = source
    if type(name) ~= 'string' or not DAR.Integer(requestId,65535) or select('#',...) > 16 then return end
    local player = DAR.GetPlayerFromId(id)
    if not player then TriggerClientEvent('esx:serverCallback',id,requestId,false,'select a character first'); return end
    local identifier = player.getIdentifier()
    local session = sessions[id]
    if not session or session.identifier ~= identifier then
        session = {identifier=identifier,requests={},order={}}
        sessions[id] = session
    end
    local cached = session.requests[requestId]
    if cached then
        if cached.reply then TriggerClientEvent('esx:serverCallback',id,requestId,table.unpack(cached.reply,1,cached.reply.n)) end
        return
    end
    if #session.order >= 32 then
        local oldest = table.remove(session.order,1)
        session.requests[oldest] = nil
    end
    local request = {}
    session.requests[requestId] = request
    session.order[#session.order+1] = requestId
    local function reply(...)
        if request.reply or sessions[id] ~= session or session.requests[requestId] ~= request then return end
        local current = DAR.GetPlayerFromId(id)
        if not current or current.getIdentifier() ~= identifier then return end
        request.reply = table.pack(...)
        TriggerClientEvent('esx:serverCallback',id,requestId,...)
    end
    ESX.TriggerServerCallback(name,requestId,id,reply,...)
    if not request.reply then SetTimeout(15000,function() reply(false,'callback timed out') end) end
end)
RegisterNetEvent('esx:useItem',function(name)
    if type(name) == 'string' then ESX.UseItem(source,name) end
end)
AddEventHandler('playerDropped',function() sessions[source] = nil end)
ESX.RegisterServerCallback('esx:getPlayerData',function(id,reply) reply(playerData(DAR.GetPlayerFromId(id))) end)
exports('getSharedObject',function() return ESX end)
