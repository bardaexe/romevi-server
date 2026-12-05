-- SPDX-License-Identifier: GPL-3.0-or-later
local ESX = { PlayerData={}, Version='leonida-compat-0.1.0' }
local pending, sequence, loaded = {}, 0, false
local function copy(value) return json.decode(json.encode(value)) end
function ESX.GetPlayerData() return copy(ESX.PlayerData) end
function ESX.IsPlayerLoaded() return loaded end
function ESX.TriggerServerCallback(name, callback, ...)
    assert(type(name) == 'string' and #name <= 128 and type(callback) == 'function', 'callback name and handler required')
    local count = 0
    for _ in pairs(pending) do count = count + 1 end
    assert(count < 32, 'too many pending ESX callbacks')
    local request = sequence
    sequence = (sequence+1)%65536
    pending[request] = callback
    TriggerServerEvent('esx:triggerServerCallback',name,request,...)
    SetTimeout(15000,function()
        local handler = pending[request]
        if handler then pending[request]=nil;handler(false,'callback timed out') end
    end)
end
RegisterNetEvent('esx:serverCallback',function(request,...)
    local handler = pending[request]
    if handler then pending[request]=nil;handler(...) end
end)
local function apply(data)
    if type(data) ~= 'table' or type(data.accounts) ~= 'table' or type(data.inventory) ~= 'table' or type(data.job) ~= 'table' then return end
    local previous = ESX.PlayerData
    ESX.PlayerData = copy(data)
    if not loaded then loaded=true;TriggerEvent('esx:playerLoaded',ESX.GetPlayerData())
    else
        TriggerEvent('esx:playerData',ESX.GetPlayerData())
        if json.encode(previous.job) ~= json.encode(data.job) then TriggerEvent('esx:setJob',copy(data.job),copy(previous.job)) end
        for _, account in ipairs(data.accounts) do TriggerEvent('esx:setAccountMoney',copy(account)) end
    end
end
RegisterNetEvent('dar:playerData',function(data)
    if type(data) ~= 'table' or type(data.accounts) ~= 'table' or type(data.inventory) ~= 'table' then return end
    local converted = copy(data)
    converted.money, converted.accounts, converted.inventory = data.accounts.cash, {}, {}
    for _, name in ipairs({'cash','bank'}) do converted.accounts[#converted.accounts+1] = {name=name,money=data.accounts[name],label=name=='cash' and 'Cash' or 'Bank'} end
    for name, count in pairs(data.inventory) do converted.inventory[#converted.inventory+1] = {name=name,count=count,label=name} end
    table.sort(converted.inventory,function(a,b) return a.name < b.name end)
    apply(converted)
end)
RegisterNetEvent('dar:characterRequired',function()
    ESX.PlayerData, loaded, pending = {}, false, {}
    TriggerEvent('esx:onPlayerLogout')
end)
CreateThread(function()
    ESX.TriggerServerCallback('esx:getPlayerData',function(data) if type(data)=='table' then apply(data) end end)
end)
exports('getSharedObject',function() return ESX end)
