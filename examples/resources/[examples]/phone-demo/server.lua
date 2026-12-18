-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- phone-demo: take the phone out once spawned. `/ring` rings you.

local PICTURES = { 'icon', 'sunset', 'sea', 'grid' }
local DRINKS = { 'Coffee', 'Tea', 'Water' }

local sound = {} -- player id -> whether the demo's sound row says on

local function demoRows(player)
    return {
        title = 'Demo',
        subtitle = 'Rows from the server',
        rows = { 'Say hello', 'Drinks', sound[player.Id] and 'Sound: on' or 'Sound: off' },
        section = 'Options',
        list = DRINKS,
    }
end

Player.OnSpawned(function(player)
    local phone = player.Phone
    for _, name in ipairs(PICTURES) do
        phone:SetPicture(name, Resource.LoadFile('pictures/' .. name .. '.png'))
    end
    sound[player.Id] = true
    local demo = phone:AddApp({ label = 'Demo', icon = 'settings', badge = true })
    if demo then demo:ShowRows(demoRows(player)) end
    local photos = phone:AddApp({ label = 'Demo Photos', icon = 'icon' })
    if photos then
        photos:ShowGallery({
            { title = 'Warm', pictures = { 'sunset', 'grid' } },
            { title = 'Cool', pictures = { 'sea' } },
        })
    end
    phone.Contacts:Set({
        { id = 'mechanic', name = 'Mechanic', actions = { 'call', 'message' } },
        { id = 'office', name = 'Office', actions = { 'call' } },
    })
    phone.Messages:SetThreads({ { id = 'office', title = 'Office' } })
    phone.Messages:Push('office', { from = 'them', text = 'Welcome to the demo. Open me and reply.' })
    phone.Messages:SetReplies('office', { 'Thanks', 'Call me' })
    phone.News:Set({
        { id = 'welcome', headline = 'The phone is the server\'s', byline = 'Demo', text = 'Every row here came from a resource.' },
    })
end)

Phone.OnAppOpened(function(player, app)
    if type(app) ~= 'string' then app:SetBadge(false) end
end)

Phone.OnRowSelected(function(player, app, row, inList)
    if inList then
        player:Notify(DRINKS[row] .. ' it is.')
    elseif row == 1 then
        player:Notify('Hello from the server.')
    elseif row == 3 then
        sound[player.Id] = not sound[player.Id]
        app:ShowRows(demoRows(player))
    end
end)

Phone.OnPhotoSelected(function(player, app, album, photo)
    player:Notify('Album ' .. album .. ', picture ' .. photo)
end)

Phone.OnContactAction(function(player, id, action)
    if action == 'call' then
        player.Phone.Call:Start({ name = id == 'office' and 'Office' or 'Mechanic', status = 'Calling' })
    else
        player.Phone.Messages:Push('office', { from = 'them', text = 'Write to the office instead.' })
    end
end)

Phone.OnMessageReply(function(player, id, index, text)
    if text == 'Call me' then
        player.Phone.Call:Ring({ name = 'Office' })
    else
        player.Phone.Messages:Push(id, { from = 'them', text = 'You are welcome.' })
    end
end)

Phone.OnCallAnswered(function(player, call)
    call:SetStatus('Connected')
end)

Phone.OnNewsOpened(function(player, id)
    player:Notify('You read ' .. id)
end)

Command.Register('ring', function(player)
    if not player then return end
    player.Phone.Call:Ring({ name = 'Office' })
end)

Player.OnLeft(function(player)
    sound[player.Id] = nil
end)
