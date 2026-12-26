-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The server side, and the in-game function it runs in each player's game.
--
--   MapProp.FindNear(position, radius, models)   the map's own props of these models near here
--   Dui.Create(page, options), dui:AddQuad(...)  the page, on a rectangle above the machine
--   Key.WasPressed(key)                          the player's own prompt: E deposits, R withdraws
--   dui:SetFocus(focus, cursor)                  H: the mouse on the page, to click its buttons
--
-- Try it: `atms = false` under [places] in server.toml (the game's own machines are closed then),
-- start atm-page, join and walk up to a cash machine. Finding the map's props is new and still needs
-- checking in the game; the models below are cash machines from the game's catalog of objects.

-- The cash machines' models outside, as the catalog names them: a search takes up to 16.
local MACHINES = {
    'prop_am_atm_bankofliberty_01a', 'prop_am_atm_bluecourt_01a', 'prop_am_atm_conv_01a',
    'prop_am_atm_fircroft_01a', 'prop_am_atm_fleeca_01a', 'prop_am_atm_fleeca_02a',
    'prop_am_atm_generic_01a', 'prop_am_atm_generic_02a', 'prop_am_atm_heath_01a',
    'prop_am_atm_hobbsmilford_01a', 'prop_am_atm_leonida_01a', 'prop_am_atm_lombank_01a',
    'prop_am_atm_mazebank_01a', 'prop_am_atm_shorefront_01a', 'prop_am_atm_03a', 'prop_am_atm_05a',
}
-- How much one press moves, in dollars.
local STEP = 100

local Machine = InGameFunction(function(machines)
    -- How far a machine is looked for, how near the player must stand to use it (metres), and
    -- how often the search runs (milliseconds).
    local LOOK, USE, EVERY = 30.0, 2.0, 500
    -- Where the page goes: above the machine's origin, and its size in metres (4:3, as the page).
    local ABOVE, WIDTH, HEIGHT = Vector3(0.0, 0.0, 1.9), 0.6, 0.45
    -- Where the page waits while no machine is near: far under the map, out of sight.
    local AWAY = Vector3(0.0, 0.0, -1000.0)
    local page = Dui.Create('ui/atm.html', { width = 640, height = 480 })
    local near, shown, looked = nil, false, -EVERY
    Server.OnMessage(function(message)
        if message.leave then page:SetFocus(false) else page:Send(message) end
    end)
    while true do
        local here = Native.Entity.GET_ENTITY_COORDS(Native.Player.PLAYER_PED_ID(), true)
        if Timer.Now() - looked >= EVERY then
            looked = Timer.Now()
            near = MapProp.FindNear(here, LOOK, machines)[1]
        end
        local close = near ~= nil and (near.position - here):Length() <= USE
        if close and not shown then
            page:AddQuad('screen', {
                position = near.position + ABOVE,
                rotation = near.rotation,
                width = WIDTH, height = HEIGHT,
            })
            shown = true
            Server.Report({ action = 'open' })
        elseif not close and shown then
            page:AddQuad('screen', { position = AWAY, width = WIDTH, height = HEIGHT })
            shown = false
            page:SetFocus(false)
        end
        if close and Key.WasPressed('E') then Server.Report({ action = 'deposit' }) end
        if close and Key.WasPressed('R') then Server.Report({ action = 'withdraw' }) end
        if close and Key.WasPressed('H') then page:SetFocus(true, true) end
        Thread.Wait(0)
    end
end)

-- What the page shows: the player's balances as the server keeps them, and the last answer.
local function balance(player, note)
    return { cash = player:GetCash(), bank = player:GetBank(), note = note }
end

-- What a player asked for, with a key or on the page: `action` is 'open', 'deposit' or 'withdraw'.
local tasks = {}
local function act(player, action)
    local task, note = tasks[player.Id], nil
    if not task then return end
    if action == 'deposit' then
        local done, why = player:Deposit(STEP)
        note = done and ('Deposited $' .. STEP) or ('Not deposited: ' .. tostring(why))
    elseif action == 'withdraw' then
        local done, why = player:Withdraw(STEP)
        note = done and ('Withdrew $' .. STEP) or ('Not withdrawn: ' .. tostring(why))
    end
    task:Send(balance(player, note))
end

Player.OnSpawned(function(player)
    local task = Machine:Run(player, MACHINES)
    tasks[player.Id] = task
    task:OnReport(function(data) act(player, data.action) end)
end)
Player.OnLeft(function(player) tasks[player.Id] = nil end)

-- The page's buttons, clicked with the mouse. The page has the keyboard then, so it says too when
-- the player is done.
Nui.OnCallback('press', function(player, action) act(player, action) end)
Nui.OnCallback('leave', function(player)
    local task = tasks[player.Id]
    if task then task:Send({ leave = true }) end
end)
