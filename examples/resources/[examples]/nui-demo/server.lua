-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- The server side of the page.
--
--   Nui.Send(player, data)               the page's Nui.onMessage handler gets `data`
--   Nui.SetFocus(player, focus, cursor)  the page gets the keyboard (and the mouse)
--   Nui.OnCallback(name, fn)             answers the page's Nui.call(name, data); fn(player, data)
--                                        returns the answer
--
-- Try it from the server console:  nui-demo <player id>   (or `/nui-demo` as a player)

local clicks = {}  -- player -> how many times they clicked

-- The page says when it has loaded: only then can it hear messages.
Nui.OnCallback('ready', function(player)
    clicks[player] = clicks[player] or 0
    Nui.Send(player, { action = 'hud', text = 'nui-demo is running' })
    return { name = player.Name, clicks = clicks[player] }
end)

Nui.OnCallback('click', function(player, data)
    clicks[player] = (clicks[player] or 0) + 1
    print(('%s clicked the page (%d): %s'):format(player.Name, clicks[player], tostring(data.note)))
    return { clicks = clicks[player] }
end)

Nui.OnCallback('close', function(player)
    Nui.SetFocus(player, false)
    Nui.Send(player, { action = 'panel', open = false })
    return 'ok'
end)

local function open(player)
    Nui.Send(player, { action = 'panel', open = true, clicks = clicks[player] or 0 })
    Nui.SetFocus(player, true, true)
end

-- From the console: `nui-demo 1`. From a player: `/nui-demo` opens their own.
Command.Register('nui-demo', function(player, args)
    local target = player or args[1]
    if not target then
        print('usage: nui-demo <player id>')
        return
    end
    open(target)
end, {
    help = 'Open the demo page for a player',
    params = { { name = 'player', type = 'player', optional = true } },
})

-- Every player's page shows how long the server has run, once a second.
Timer.Every(1000, function()
    Nui.SendAll({ action = 'uptime', seconds = Timer.Now() // 1000 })
end)

Player.OnLeft(function(player)
    clicks[player] = nil
end)
