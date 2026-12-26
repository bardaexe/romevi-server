-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The server side, and the in-game function it runs in every player's game.
--
--   dui:SetOnModelScreen(models, { use = true, hold = actions })   the page on the machines' glass
--   dui:GetModelScreen()        whether a machine's screen is up, and whether the player uses it
--   Key.WasPressed(key)         the keyboard, passed on to the page
--   Player.OnModelScreenOpened  the server hears the visit; the game's own transfers are refused
--
-- Try it: `set atms on`, `ensure atm-screen`, join and use one of the game's cash machines.

-- The cash machines' props, as the docs' catalog names them. Which of them carry the screen is
-- seen in the game's log with the developer switch ROMEVI_SCREENS_TRACE=1.
local MACHINES = { 'prop_am_atm_03a', 'prop_am_atm_05a', 'prop_am_atm_05b' }

-- The game's actions its menu under the page answers to, held for the page while the player
-- uses the machine. None is listed yet: the machine's own actions still need finding in the
-- game, so the keyboard drives the page.
local HELD = {}

-- The keys the page answers to.
local KEYS = { 'UP', 'DOWN', 'RETURN', 'BACK' }

local BankScreen = InGameFunction(function(machines, held, keys)
    local glass = Dui.Create('ui/bank.html', { width = 1024, height = 768 })
    if not glass:SetOnModelScreen(machines, { use = true, hold = held }) then
        print('this game cannot show pages on its cash machines')
        return
    end
    while true do
        local screen = glass:GetModelScreen()
        if screen ~= nil and screen.used then
            for _, key in ipairs(keys) do
                if Key.WasPressed(key) then glass:Send({ key = key }) end
            end
        end
        Thread.Wait(0)
    end
end)

BankScreen:RunForAll(MACHINES, HELD, KEYS)

-- The page asks for the balances and moves money; only while its player uses the machine. That they
-- do is their game's word, so this decides nothing of worth by it: the money is the player's own.
Nui.OnCallback('balances', function(player)
    if player:GetModelScreen() == nil then return { ok = false } end
    return { ok = true, cash = player:GetCash(), bank = player:GetBank() }
end)

Nui.OnCallback('move', function(player, data)
    if player:GetModelScreen() == nil then return { ok = false } end
    local amount = math.tointeger(tonumber(data.amount)) or 0
    local ok
    if data.to == 'bank' then ok = player:Deposit(amount) else ok = player:Withdraw(amount) end
    return { ok = ok == true, cash = player:GetCash(), bank = player:GetBank() }
end)

Player.OnModelScreenOpened(function(player, screen)
    if screen.resource == Resource.Name then print(player.Name .. ' uses a cash machine') end
end)
