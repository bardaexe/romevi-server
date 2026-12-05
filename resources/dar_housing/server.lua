local DAR = exports.dar_core:getSharedObject()
local config = DAR.GetConfig()
local homes, occupants = {}, {}
MySQL.query('CREATE TABLE IF NOT EXISTS dar_properties (id TEXT PRIMARY KEY, data TEXT NOT NULL)', {})
for id in pairs(config.Properties) do
    local saved = MySQL.scalar('SELECT data FROM dar_properties WHERE id=?', { id })
    homes[id] = saved and json.decode(saved) or { keys = {}, storage = {} }
end
local function access(player, home)
    local identifier = player and player.getIdentifier()
    return identifier ~= nil and (home.owner == identifier or home.keys[identifier] == true)
end
local function near(id, position)
    local at = GetEntityCoords(GetPlayerPed(id))
    if not at then return false end
    return (at.x-position.x)^2 + (at.y-position.y)^2 + (at.z-position.z)^2 <= 9
end
local function statement(id, home)
    return { query='INSERT INTO dar_properties VALUES (?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data', values={ id, json.encode(home) } }
end
local function context(id, property)
    if type(property) ~= 'string' then return nil end
    local player, definition, home = DAR.GetPlayerFromId(id), config.Properties[property], homes[property]
    if not player or not definition or not home then return nil end
    return player, definition, home
end
DAR.RegisterServerCallback('housing:list', function(id, reply)
    local output = {}
    local player = DAR.GetPlayerFromId(id)
    for key, definition in pairs(config.Properties) do
        output[#output+1] = { id=key, price=definition.price, entrance=definition.entrance, owned=homes[key].owner~=nil, hasKey=access(player, homes[key]) }
    end
    reply(true, output)
end)
DAR.RegisterServerCallback('housing:buy', function(id, reply, property)
    local player, definition, home = context(id, property)
    if not player or not player.getIdentifier() or home.owner or not near(id, definition.entrance) or not DAR.Integer(definition.price, config.MaxBalance) then reply(false, 'unavailable'); return end
    local data = player.getData()
    if data.accounts.bank < definition.price then reply(false, 'insufficient funds'); return end
    local nextHome = { owner=player.getIdentifier(), keys={}, storage={} }
    data.accounts.bank = data.accounts.bank - definition.price
    player.commit(data, { statement(property, nextHome) })
    homes[property] = nextHome
    reply(true)
end)
DAR.RegisterServerCallback('housing:sell', function(id, reply, property)
    local player, definition, home = context(id, property)
    if not player or home.owner ~= player.getIdentifier() or not near(id, definition.entrance) or next(home.storage) then reply(false, 'empty storage and return to the entrance'); return end
    local data = player.getData()
    local proceeds = math.floor(definition.price * config.SellMultiplier)
    if data.accounts.bank + proceeds > config.MaxBalance then reply(false, 'balance limit'); return end
    data.accounts.bank = data.accounts.bank + proceeds
    local nextHome = { keys={}, storage={} }
    player.commit(data, { statement(property, nextHome) })
    homes[property] = nextHome
    for guest, house in pairs(occupants) do
        if house == property then
            SetEntityCoords(GetPlayerPed(guest), definition.entrance.x, definition.entrance.y, definition.entrance.z)
            occupants[guest] = nil
        end
    end
    reply(true)
end)
DAR.RegisterServerCallback('housing:enter', function(id, reply, property)
    local player, definition, home = context(id, property)
    if not player or not access(player, home) or occupants[id] or not near(id, definition.entrance) then reply(false, 'access denied'); return end
    SetEntityCoords(GetPlayerPed(id), definition.interior.x, definition.interior.y, definition.interior.z)
    occupants[id] = property
    reply(true, definition.interior)
end)
DAR.RegisterServerCallback('housing:leave', function(id, reply)
    local property = occupants[id]
    if not property then reply(false, 'outside'); return end
    local entrance = config.Properties[property].entrance
    SetEntityCoords(GetPlayerPed(id), entrance.x, entrance.y, entrance.z)
    occupants[id] = nil
    reply(true, entrance)
end)
DAR.RegisterServerCallback('housing:key', function(id, reply, property, target, grant)
    local player, definition, home = context(id, property)
    local other = DAR.Integer(target, 1000000000) and DAR.GetPlayerFromId(target)
    local identifier = other and other.getIdentifier()
    if not player or not identifier or home.owner ~= player.getIdentifier() or type(grant) ~= 'boolean' or identifier == home.owner then reply(false, 'access denied'); return end
    local nextHome = DAR.Copy(home)
    nextHome.keys[identifier] = grant or nil
    MySQL.transaction({ statement(property, nextHome) })
    homes[property] = nextHome
    if not grant and occupants[target] == property then
        SetEntityCoords(GetPlayerPed(target), definition.entrance.x, definition.entrance.y, definition.entrance.z)
        occupants[target] = nil
    end
    reply(true)
end)
DAR.RegisterServerCallback('housing:storage', function(id, reply, property, item, count, deposit)
    local player, definition, home = context(id, property)
    if not player or not access(player, home) or occupants[id] ~= property or not near(id, definition.interior) then reply(false, 'access denied'); return end
    if item == nil then reply(true, DAR.Copy(home.storage)); return end
    if type(item) ~= 'string' or not config.Items[item] or not DAR.Integer(count, 1000000) or count == 0 or type(deposit) ~= 'boolean' then reply(false, 'invalid item or count'); return end
    local data, nextHome = player.getData(), DAR.Copy(home)
    local carried, stored = data.inventory[item] or 0, home.storage[item] or 0
    if deposit then
        if carried < count then reply(false, 'insufficient items'); return end
        local weight = 0
        for name, quantity in pairs(home.storage) do weight = weight + config.Items[name].weight * quantity end
        if weight + config.Items[item].weight * count > config.MaxWeight * 10 then reply(false, 'storage full'); return end
        carried, stored = carried-count, stored+count
    else
        if stored < count or not player.canCarryItem(item, count) then reply(false, 'insufficient items or capacity'); return end
        carried, stored = carried+count, stored-count
    end
    data.inventory[item] = carried > 0 and carried or nil
    nextHome.storage[item] = stored > 0 and stored or nil
    player.commit(data, { statement(property, nextHome) })
    homes[property] = nextHome
    reply(true, DAR.Copy(nextHome.storage))
end)
AddEventHandler('playerDropped', function() occupants[source] = nil end)
AddEventHandler('onResourceStop', function(resource)
    if resource ~= GetCurrentResourceName() then return end
    for id, property in pairs(occupants) do
        local entrance = config.Properties[property].entrance
        SetEntityCoords(GetPlayerPed(id), entrance.x, entrance.y, entrance.z)
    end
end)
