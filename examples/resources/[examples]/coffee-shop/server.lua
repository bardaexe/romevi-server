-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- coffee-shop: walk to the counter, press the use key, choose a coffee.

local COUNTER = Vector3(-990.0, -2700.0, 20.0)

local counter = Interaction.Create(COUNTER, { label = 'Buy a coffee', radius = 2.0 })

local menu = Menu.Create({
    title = 'Coffee',
    items = {
        { id = 'espresso', label = 'Espresso', price = 4 },
        { id = 'latte', label = 'Latte', price = 6, description = 'With milk.' },
        { id = 'muffin', label = 'Muffin', price = 3, category = 'Something to eat' },
        { id = 'cake', label = 'Cake', price = 30, category = 'Something to eat' },
    },
})

Interaction.OnUsed(function(interaction, player)
    if interaction ~= counter then return end
    menu:Open(player, { at = counter })
end)

Menu.OnSelected(function(m, player, selection)
    if m ~= menu then return end
    local paid, why = player:RemoveCash(selection.item.price)
    if not paid then
        player:Notify(why == 'not-enough' and 'Not enough cash.' or 'You cannot pay here.', { kind = 'tip' })
        return
    end
    player:Notify(selection.item.label .. ', $' .. player:GetCash() .. ' left.', { kind = 'toast' })
end)
