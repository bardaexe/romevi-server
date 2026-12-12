-- The server side, and the in-game function it sends to every player's game.
--
--   InGameFunction(function(...) ... end)   define a function that runs in a player's game
--   fn:run(player, ...)                     run it there; -1: every player, also those who join later
--   task:send(data) / task:onReport(cb)     talk to it while it runs
--
-- Try it: `ensure hud-demo`, join, and watch the top left of the screen. F7 opens a small
-- panel (the game handles it, the server is not asked); its button reports to the server.
-- From the server console: `hud-note <text>` shows a note on everyone's HUD.

-- Runs in the player's game: everything in it is the game's (natives, keys, the page).
local Hud = InGameFunction(function(title, every)
    local open = false
    SendNUIMessage({ action = 'title', text = title })

    -- The page's buttons, answered here in the game.
    RegisterNUICallback('close', function(_, cb)
        open = false
        SetNuiFocus(false, false)
        SendNUIMessage({ action = 'panel', open = false })
        cb('ok')
    end)
    RegisterNUICallback('ping', function(data, cb)
        Report({ ping = tostring(data.text or '') })
        cb('sent')
    end)
    -- What the server sends while this runs.
    OnMessage(function(data) SendNUIMessage({ action = 'note', text = data.note }) end)

    local shown = {}
    while true do
        local ped = PLAYER_PED_ID()
        local health = GET_ENTITY_HEALTH(ped)
        local coords = GET_ENTITY_COORDS(ped, true)
        if health ~= shown.health then
            shown.health = health
            SendNUIMessage({ action = 'health', value = health })
        end
        if coords and (not shown.coords or #(coords - shown.coords) > 1.0) then
            shown.coords = coords
            SendNUIMessage({ action = 'where', x = coords.x, y = coords.y, z = coords.z })
        end
        if IsKeyJustPressed('F7') then
            open = not open
            SetNuiFocus(open, open)
            SendNUIMessage({ action = 'panel', open = open })
        end
        -- Keys are read every frame; the page only hears what changed.
        Wait(0)
    end
end)

-- One run for everyone, now and as they join.
local hud = Hud:run(-1, 'ROME VI', 250)

-- A report is the player's word: here it is only printed.
hud:onReport(function(player, data)
    print(('%s pinged from their HUD: %s'):format(GetPlayerName(player), data.ping))
end)

RegisterCommand('hud-note', function(_, args)
    hud:send({ note = table.concat(args, ' ') })
end, true)
