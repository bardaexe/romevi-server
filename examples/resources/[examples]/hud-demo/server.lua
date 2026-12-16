-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- The server side, and the in-game function it runs in every player's game.
--
--   InGameFunction(function(...) ... end)  a function that runs in a player's game
--   fn:RunForAll(...)                      run it in every game, and in those that join later
--   group:Send(data) / group:OnReport(fn)  talk to it while it runs
--
-- Try it: `ensure hud-demo`, join, and watch the top left of the screen. F7 opens a small
-- panel (the game handles it, the server is not asked); its button reports to the server.
-- From the server console: `hud-note <text>` shows a note on everyone's HUD.

-- Runs in the player's game: everything in it is the game's (natives, keys, the page).
local Hud = InGameFunction(function(title)
    local open = false
    Nui.Send({ action = 'title', text = title })

    -- The page's buttons, answered here in the game.
    Nui.OnCallback('close', function()
        open = false
        Nui.SetFocus(false)
        Nui.Send({ action = 'panel', open = false })
        return 'ok'
    end)
    Nui.OnCallback('ping', function(data)
        Server.Report({ ping = tostring(data.text or '') })
        return 'sent'
    end)
    -- What the server sends while this runs.
    Server.OnMessage(function(data)
        Nui.Send({ action = 'note', text = data.note })
    end)

    local shown = {}
    while true do
        local ped = Native.Player.PLAYER_PED_ID()
        local health = Native.Entity.GET_ENTITY_HEALTH(ped)
        local position = Native.Entity.GET_ENTITY_COORDS(ped, true)
        if health ~= shown.health then
            shown.health = health
            Nui.Send({ action = 'health', value = health })
        end
        if position and (not shown.position or position:Distance(shown.position) > 1.0) then
            shown.position = position
            Nui.Send({ action = 'where', x = position.x, y = position.y, z = position.z })
        end
        if Key.WasPressed('F7') then
            open = not open
            Nui.SetFocus(open, open)
            Nui.Send({ action = 'panel', open = open })
        end
        -- Keys are read every frame; the page only hears what changed.
        Thread.Wait(0)
    end
end)

-- One run for everyone, now and as they join.
local hud = Hud:RunForAll('ROME VI')

-- A report is the player's word: here it is only printed.
hud:OnReport(function(player, data)
    print(('%s pinged from their HUD: %s'):format(player.Name, data.ping))
end)

Command.Register('hud-note', function(_, args)
    hud:Send({ note = table.concat(args, ' ') })
end, { restricted = true, help = "Show a note on everyone's HUD" })
