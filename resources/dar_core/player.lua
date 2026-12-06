local players = {}
local installRecords = {}
-- Persist both balances before publishing either in-memory record. Lua resource
-- handlers do not yield during this transaction or the following installations.
function DAR.TransferBank(sender, recipient, amount)
    local from, to = players[sender], players[recipient]
    if sender == recipient or not from or not to or not from.isReady() or not to.isReady()
        or not from.getIdentifier() or not to.getIdentifier()
        or from.getIdentifier() == to.getIdentifier()
        or not DAR.Integer(amount, Config.MaxBalance) or amount == 0 then return false end
    local debit, credit = from.getData(), to.getData()
    if debit.accounts.bank < amount or credit.accounts.bank > Config.MaxBalance - amount then return false end
    debit.accounts.bank = debit.accounts.bank - amount
    credit.accounts.bank = credit.accounts.bank + amount
    local committed, failure = pcall(MySQL.transaction, { DAR.SaveStatement(from.getIdentifier(), debit), DAR.SaveStatement(to.getIdentifier(), credit) })
    if not committed then print('Bank transfer transaction failed: ' .. tostring(failure)); return false end
    installRecords[sender](debit)
    installRecords[recipient](credit)
    TriggerClientEvent('dar:playerData', sender, debit)
    TriggerClientEvent('dar:playerData', recipient, credit)
    return true
end
function DAR.GetPlayerFromId(id) return players[tonumber(id)] end
function DAR.GetPlayers()
    local ids = {}
    for id in pairs(players) do ids[#ids + 1] = id end
    table.sort(ids)
    return ids
end
function DAR.GetActivePlayers()
    local ids={}
    for id,player in pairs(players) do if player.isReady() then ids[#ids+1]=id end end
    table.sort(ids)
    return ids
end
function DAR.LoadPlayer(id, selected)
    if players[id] then return players[id] end
    local identifiers = GetPlayerIdentifiers(id)
    if GetGameMode() == "free-roam" and not selected then
        TriggerClientEvent("dar:characterRequired", id)
        return nil
    end
    local identifier = selected and selected.identifier or identifiers[1]
    -- Unsigned LAN players can test scripts but never acquire persistent property.
    local saved = identifier and MySQL.scalar('SELECT data FROM dar_players WHERE identifier=?', { identifier })
    local record = selected and selected.record or saved and json.decode(saved) or {
        name = GetPlayerName(id), accounts = { cash = Config.StartingCash, bank = Config.StartingBank },
        inventory = {}, job = { name = 'unemployed', grade = 0, duty = false }
    }
    local player = { source = id, identifier = identifier }
    installRecords[id] = function(nextRecord) record = DAR.Copy(nextRecord) end
    local nativeReady=GetGameMode()~='free-roam'
    function player.isReady() return nativeReady end
    function player.setReady(ready) nativeReady=ready~=false end
    function player.getIdentifier() return identifier end
    function player.getName() return record.name end
    function player.getData() return DAR.Copy(record) end
    function player.getMoney() return record.accounts.cash end
    function player.getAccount(account)
        if record.accounts[account] == nil then return nil end
        return { name = account, money = record.accounts[account] }
    end
    function player.commit(nextRecord, statements)
        -- Only server resources can call this method. Net handlers never accept records.
        assert(type(nextRecord) == 'table' and type(nextRecord.accounts) == 'table')
        for account, amount in pairs(nextRecord.accounts) do
            assert((account == 'cash' or account == 'bank') and DAR.Integer(amount, Config.MaxBalance))
        end
        assert(DAR.Integer(nextRecord.accounts.cash, Config.MaxBalance) and DAR.Integer(nextRecord.accounts.bank, Config.MaxBalance))
        local batch = statements or {}
        if identifier then batch[#batch + 1] = DAR.SaveStatement(identifier, nextRecord) end
        if #batch > 0 then MySQL.transaction(batch) end
        record = DAR.Copy(nextRecord)
        TriggerClientEvent('dar:playerData', id, record)
        return true
    end
    function player.changeAccountMoney(account, delta)
        if record.accounts[account] == nil or type(delta) ~= 'number' or math.type(delta) ~= 'integer' then return false end
        local nextRecord = player.getData()
        local amount = nextRecord.accounts[account] + delta
        if not DAR.Integer(amount, Config.MaxBalance) then return false end
        nextRecord.accounts[account] = amount
        return player.commit(nextRecord)
    end
    function player.addAccountMoney(account, amount)
        return DAR.Integer(amount, Config.MaxBalance) and player.changeAccountMoney(account, amount) or false
    end
    function player.removeAccountMoney(account, amount)
        return DAR.Integer(amount, Config.MaxBalance) and player.changeAccountMoney(account, -amount) or false
    end
    function player.addMoney(amount) return player.addAccountMoney('cash', amount) end
    function player.removeMoney(amount) return player.removeAccountMoney('cash', amount) end
    function player.getJob() return DAR.Copy(record.job) end
    function player.setJob(name, grade)
        local job = Config.Jobs[name]
        if type(name) ~= 'string' or not DAR.Integer(grade, 1000) or not job or not job.grades[tostring(grade)] then return false end
        local nextRecord = player.getData()
        nextRecord.job = { name = name, grade = grade, duty = false }
        return player.commit(nextRecord)
    end
    function player.setDuty(duty)
        if type(duty) ~= 'boolean' then return false end
        local nextRecord = player.getData()
        nextRecord.job.duty = duty
        return player.commit(nextRecord)
    end
    function player.getWeight()
        local weight = 0
        for name, count in pairs(record.inventory) do weight = weight + Config.Items[name].weight * count end
        return weight
    end
    function player.getInventoryItem(name)
        local item = Config.Items[name]
        if not item then return nil end
        return { name = name, label = item.label, weight = item.weight, count = record.inventory[name] or 0 }
    end
    function player.canCarryItem(name, count)
        local item = Config.Items[name]
        return item ~= nil and DAR.Integer(count, 1000000) and player.getWeight() + item.weight * count <= Config.MaxWeight
    end
    function player.changeInventoryItem(name, delta)
        if type(delta) ~= 'number' or math.type(delta) ~= 'integer' or not Config.Items[name] then return false end
        local count = (record.inventory[name] or 0) + delta
        if not DAR.Integer(count, 1000000) or (delta > 0 and not player.canCarryItem(name, delta)) then return false end
        local nextRecord = player.getData()
        nextRecord.inventory[name] = count > 0 and count or nil
        return player.commit(nextRecord)
    end
    function player.addInventoryItem(name, count)
        return DAR.Integer(count, 1000000) and player.changeInventoryItem(name, count) or false
    end
    function player.removeInventoryItem(name, count)
        return DAR.Integer(count, 1000000) and player.changeInventoryItem(name, -count) or false
    end
    players[id] = player
    player.commit(record)
    return player
end
AddEventHandler('playerJoining', function() DAR.LoadPlayer(source) end)
AddEventHandler('playerDropped', function() players[source] = nil; installRecords[source] = nil end)
-- Local lifecycle event from the resource host; it is never registered as a
-- network event, and character selection alone does not dispatch it.
AddEventHandler('dar:nativeEntered',function()
    local player=players[source]
    if player then player.setReady() end
end)
CreateThread(function() for _, id in ipairs(GetPlayers()) do DAR.LoadPlayer(id) end end)
DAR.RegisterServerCallback('dar:getPlayerData', function(id, reply)
    reply(true, DAR.GetPlayerFromId(id).getData())
end)
DAR.RegisterServerCallback('dar:setDuty', function(id, reply, duty)
    reply(DAR.GetPlayerFromId(id).setDuty(duty))
end)
