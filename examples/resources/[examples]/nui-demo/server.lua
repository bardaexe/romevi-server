-- The server side of the page. There is no client side.
--
--   SendNUIMessage(player, data)              the page gets `data` as a 'message' event
--   SetNuiFocus(player, hasFocus, hasCursor)  the page gets the keyboard (and the mouse)
--   RegisterNUICallback(name, function(data, cb) ... end)
--                                             what the page calls with fetch(); `source` is the player
--
-- Try it from the server console:  nui-demo <player id>   (or `/nui-demo` as a player)

local clicks = {}

-- The page says when it has loaded: only then can it hear messages.
RegisterNUICallback('ready', function(_, cb)
    local player = source
    clicks[player] = clicks[player] or 0
    cb({ name = GetPlayerName(player), clicks = clicks[player] })
    SendNUIMessage(player, { action = 'hud', text = 'nui-demo is running' })
end)

RegisterNUICallback('click', function(data, cb)
    local player = source
    clicks[player] = (clicks[player] or 0) + 1
    print(('%s clicked the page (%d): %s'):format(GetPlayerName(player), clicks[player], tostring(data.note)))
    cb({ clicks = clicks[player] })
end)

RegisterNUICallback('close', function(_, cb)
    local player = source
    SetNuiFocus(player, false, false)
    SendNUIMessage(player, { action = 'panel', open = false })
    cb('ok')
end)

local function open(player)
    SendNUIMessage(player, { action = 'panel', open = true, clicks = clicks[player] or 0 })
    SetNuiFocus(player, true, true)
end

-- From the console: `nui-demo 1`. From a player: `/nui-demo` opens their own.
RegisterCommand('nui-demo', function(player, args)
    local target = player ~= 0 and player or tonumber(args[1])
    if not target then
        print('usage: nui-demo <player id>')
        return
    end
    open(target)
end, false)

-- Every player's page shows how long the resource has run, once a second.
CreateThread(function()
    while true do
        Wait(1000)
        SendNUIMessage(-1, { action = 'uptime', seconds = math.floor(GetGameTimer() / 1000) })
    end
end)

AddEventHandler('playerDropped', function()
    clicks[source] = nil
end)
