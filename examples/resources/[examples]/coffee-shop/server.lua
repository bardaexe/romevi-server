-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- coffee-shop: walk to the counter, press the use key, choose what to do, then a coffee.

local COUNTER = Vector3(-990.0, -2700.0, 20.0)

local menu = Menu.Create({
    title = 'Coffee',
    items = {
        { id = 'espresso', label = 'Espresso', price = 4 },
        { id = 'latte', label = 'Latte', price = 6, description = 'With milk.' },
        { id = 'muffin', label = 'Muffin', price = 3, category = 'Something to eat' },
        { id = 'cake', label = 'Cake', price = 30, category = 'Something to eat' },
    },
})

Interaction.Create(COUNTER, {
    {
        id = 'buy_coffee', label = 'Buy a coffee', radius = 2.0,
        action = function(player, interaction)
            menu:Open(player, { at = interaction })
        end,
    },
    {
        id = 'ask_credit', label = 'Ask for credit', radius = 2.0, data = { most = 3 },
        -- Only for who has almost nothing left.
        canInteract = function(player, interaction, option)
            local cash = player:GetCash()
            return cash ~= nil and cash < option.data.most
        end,
        action = function(player)
            player:Notify('No credit here.', { kind = 'toast' })
        end,
    },
}, { label = 'Coffee counter' })

Menu.OnSelected(function(m, player, selection)
    if m ~= menu then return end
    local paid, why = player:RemoveCash(selection.item.price)
    if not paid then
        player:Notify(why == 'not-enough' and 'Not enough cash.' or 'You cannot pay here.', { kind = 'tip' })
        return
    end
    player:Notify(selection.item.label .. ', $' .. player:GetCash() .. ' left.', { kind = 'toast' })
end)
