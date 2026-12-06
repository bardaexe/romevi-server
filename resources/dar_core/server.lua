DAR = {}
local callbacks = {}
function DAR.Copy(value) return json.decode(json.encode(value)) end
function DAR.Integer(value, maximum)
    return type(value) == 'number' and math.type(value) == 'integer' and value >= 0 and value <= maximum
end
function DAR.GetConfig() return DAR.Copy(Config) end
function DAR.IsAdmin(id)
    if id == 0 then return true end
    for _, identifier in ipairs(GetPlayerIdentifiers(id)) do
        for _, admin in ipairs(Config.Admins) do if identifier == admin then return true end end
    end
    return false
end
function DAR.RegisterServerCallback(name, handler)
    assert(type(name) == 'string' and type(handler) == 'function')
    callbacks[name] = handler
end
local function requestCallback(response, characterOnly, request, name, args)
    local id = source
    if not DAR.Integer(request, 1000000000) or request == 0 or type(name) ~= 'string' or type(args) ~= 'table' or #args > 16 then
        RecordSecurityRefusal('callback_refused', 'invalid callback envelope')
        return
    end
    local handler = callbacks[name]
    local selecting = name == 'character:list' or name == 'character:create' or name == 'character:select'
    if not handler or (characterOnly and not selecting) or (not selecting and not DAR.GetPlayerFromId(id)) then
        RecordSecurityRefusal('callback_refused', 'unknown callback or unavailable player')
        TriggerClientEvent(response, id, request, false, 'unknown callback or player')
        return
    end
    local answered = false
    handler(id, function(...)
        if answered then return end
        answered = true
        TriggerClientEvent(response, id, request, ...)
    end, table.unpack(args))
end
RegisterNetEvent('dar:request', function(...)
    requestCallback('dar:response', false, ...)
end)
-- A separate response channel prevents native UI request IDs from colliding
-- with Lua scripts' independently numbered pending callbacks.
RegisterNetEvent('dar:uiRequest', function(...)
    requestCallback('dar:uiResponse', true, ...)
end)
MySQL.query('CREATE TABLE IF NOT EXISTS dar_players (identifier TEXT PRIMARY KEY, data TEXT NOT NULL)', {})
function DAR.SaveStatement(identifier, record)
    return { query = 'INSERT INTO dar_players VALUES (?,?) ON CONFLICT(identifier) DO UPDATE SET data=excluded.data', values = { identifier, json.encode(record) } }
end
exports('getSharedObject', function() return DAR end)
exports('isAdmin', function(id) return DAR.IsAdmin(id) end)
