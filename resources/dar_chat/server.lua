local DAR = exports.dar_core:getSharedObject()
local cooling = {}
local radius = 30.0

local function clean(text)
    if type(text) ~= 'string' or #text > 1024 or text:find('[%c]') then return nil end
    local count = utf8.len(text)
    if not count or count > 240 then return nil end
    text = text:match('^%s*(.-)%s*$')
    if text == '' then return nil end
    return text
end

local function author(player)
    if GetGameMode() ~= 'free-roam' then return GetPlayerName(player.source) end
    -- Identity comes from the selected server record; never from event fields.
    local identity = player.getData().identity
    if type(identity) ~= 'table' or type(identity.firstName) ~= 'string' or type(identity.lastName) ~= 'string' then return nil end
    return identity.firstName .. ' ' .. identity.lastName
end

local function nearby(a, b)
    if type(a) ~= 'table' or type(b) ~= 'table' then return false end
    local total = 0
    for _, axis in ipairs({ 'x', 'y', 'z' }) do
        if type(a[axis]) ~= 'number' or type(b[axis]) ~= 'number' then return false end
        total = total + (a[axis] - b[axis]) ^ 2
    end
    return total <= radius ^ 2
end

local function send(id, text, channel)
    local player = DAR.GetPlayerFromId(id)
    text = clean(text)
    if not text or not player or not player.isReady() or cooling[id] then return end
    if channel == 'admin' and not DAR.IsAdmin(id) then return end
    local name = author(player)
    if not name then return end
    local origin = channel == 'proximity' and GetEntityCoords(GetPlayerPed(id)) or nil
    if channel == 'proximity' and not origin then return end
    local token = {}
    cooling[id] = token
    SetTimeout(800, function() if cooling[id] == token then cooling[id] = nil end end)
    local line = { speaker = id, author = name, text = text, channel = channel, system = false }
    for _, target in ipairs(DAR.GetActivePlayers()) do
        local visible = channel == 'ooc' or (channel == 'admin' and DAR.IsAdmin(target))
            or (channel == 'proximity' and nearby(origin, GetEntityCoords(GetPlayerPed(target))))
        if visible then TriggerClientEvent('dar:chatLine', target, line) end
    end
end

RegisterNetEvent('dar:chatSend', function(text) send(source, text, 'proximity') end)
RegisterCommand('say', function(id, args) send(id, table.concat(args, ' '), 'proximity') end, false)
RegisterCommand('y', function(id, args) send(id, table.concat(args, ' '), 'ooc') end, false)
RegisterCommand('Y', function(id, args) send(id, table.concat(args, ' '), 'ooc') end, false)
RegisterCommand('a', function(id, args) send(id, table.concat(args, ' '), 'admin') end, true)
AddEventHandler('playerDropped', function() cooling[source] = nil end)
