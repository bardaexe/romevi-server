-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- pause-garage: press Esc, open the garage and try each row.
--
--   /garage          opens the page (where the player's game can)
--   /garage rename   changes a row for everyone, also while the page is open; in the server
--                    window too: garage rename
--   /garage only     shows a row to the player who types it, and to nobody else

local paperwork = PausePage.Create({
    title = 'Paperwork',
    sections = {
        { title = 'Insurance', rows = {
            { id = 'state', kind = 'text', label = 'Your car is insured.' },
            { id = 'cancel', kind = 'action', label = 'Cancel the insurance' },
        } },
    },
})

local page = PausePage.Create({
    title = 'Garage',
    description = 'Your car, wherever you are.',
    sections = {
        { id = 'car', title = 'My car', rows = {
            { id = 'bring', kind = 'action', label = 'Bring my car', description = 'Costs $50.' },
            { id = 'lock', kind = 'toggle', label = 'Lock when I leave', value = true },
            { id = 'colour', kind = 'choice', label = 'Colour', choices = { 'Red', 'Blue', 'Black' } },
            { id = 'horn', kind = 'slider', label = 'Horn volume', value = 5 },
            { id = 'owned', kind = 'text', label = 'Cars owned: 1' },
            { id = 'secret', kind = 'text', label = 'A secret offer', hidden = true },
        } },
        { title = 'More', rows = {
            { id = 'paperwork', kind = 'page', label = 'Paperwork', page = paperwork },
        } },
    },
})

PauseEntry.Create({ label = 'Garage', pages = { page } })

PausePage.OnSelected(function(shown, player, selection)
    if shown == page and selection.row.id == 'bring' then
        player:Notify('Your car is on its way.')
    elseif shown == paperwork and selection.row.id == 'cancel' then
        paperwork:SetRowFor(player, 'state', { label = 'Your car is not insured.' })
        paperwork:SetRowFor(player, 'cancel', { disabled = true })
    end
end)

PausePage.OnChanged(function(shown, player, change)
    print(player.Name, 'set', change.row.id, 'from', change.previous, 'to', change.value)
end)

local renamed = 0

Command.Register('garage', function(player, args)
    if args[1] == 'rename' then
        renamed = renamed + 1
        page:SetRow('bring', { label = 'Bring my car (' .. renamed .. ')' })
        return 'Renamed.'
    end
    if not player then return 'Only "garage rename" works from the server window.' end
    if args[1] == 'only' then
        page:SetRowFor(player, 'secret', { hidden = false })
        return 'Only you see the offer.'
    end
    local opened, why = page:Open(player)
    return opened and 'Opening.' or 'Not opened: ' .. why
end, { params = { { name = 'what', optional = true, choices = { 'rename', 'only' } } } })
