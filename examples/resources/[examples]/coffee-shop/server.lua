-- coffee-shop: walk to the counter, press the use key, choose a coffee.

local COUNTER = Vector3(-990.0, -2700.0, 20.0)
local START_MONEY = 20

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

-- A player's money, kept by account so it lasts across visits.
local function money(player)
    local key = 'money:' .. tostring(player.Account or player.Id)
    return Storage.Get(key) or START_MONEY, key
end

Interaction.OnUsed(function(interaction, player)
    if interaction ~= counter then return end
    menu:Open(player, { at = counter })
end)

Menu.OnSelected(function(m, player, selection)
    if m ~= menu then return end
    local have, key = money(player)
    local price = selection.item.price
    if have < price then
        player:Notify('Not enough money.', { kind = 'tip' })
        return
    end
    Storage.Set(key, have - price)
    player:Notify(selection.item.label .. ', $' .. (have - price) .. ' left.', { kind = 'toast' })
end)

Command.Register('money', function(player)
    if not player then return end
    return '$' .. money(player)
end)
