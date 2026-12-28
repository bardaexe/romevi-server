-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- phone-apps: take the phone out once spawned and open Notes or Jobs. `/jobs` opens Jobs.

local MOST_NOTES = 20
local LONGEST_NOTE = 120

-- Notes: a page -----------------------------------------------------------------------------

local Notes = Phone.DefineApp({
    id = 'notes',
    label = 'Notes',
    icon = 'pictures/notes.png',
    page = 'ui/notes.html',
})

local kept = {} -- player id -> their notes, a list of texts

-- The phone keeps nothing over a restart; the resource does, by the player's account.
local function noteKey(player)
    return player.Account and 'notes:' .. player.Account
end

local function notesOf(player)
    if not kept[player.Id] then
        local key = noteKey(player)
        kept[player.Id] = key and Storage.Get(key) or {}
    end
    return kept[player.Id]
end

local function changed(player)
    local key = noteKey(player)
    if key then Storage.Set(key, notesOf(player)) end
    local app = player.Phone:FindApp(Notes)
    if app then app:SetBadge(#notesOf(player)) end
    return notesOf(player)
end

-- The page asks; the server checks, and its answer is what the page shows.
Nui.OnCallback('notes', function(player)
    return notesOf(player)
end)

Nui.OnCallback('add', function(player, data)
    local text = type(data) == 'table' and data.text
    local notes = notesOf(player)
    if type(text) == 'string' and #text > 0 and #text <= LONGEST_NOTE and #notes < MOST_NOTES then
        table.insert(notes, text)
    end
    return changed(player)
end)

Nui.OnCallback('remove', function(player, data)
    local place = type(data) == 'table' and data.place
    local notes = notesOf(player)
    if math.type(place) == 'integer' and notes[place] then table.remove(notes, place) end
    return changed(player)
end)

-- Jobs: a list ------------------------------------------------------------------------------

local taken = {} -- player id -> the id of the job they took

local function take(player, app, entry)
    local before = taken[player.Id] and app:GetEntry(taken[player.Id])
    taken[player.Id] = entry.id
    if before then app:SetEntry(before.id, { note = '$' .. before.data.pay }) end
    app:SetEntry(entry.id, { note = 'Yours' })
    player:Notify(entry.label .. ' pays $' .. entry.data.pay .. '.')
end

local function job(id, label, pay, body, tab)
    return {
        id = id,
        label = label,
        note = '$' .. pay,
        body = body,
        tab = tab,
        data = { pay = pay },
        options = {
            {
                id = 'take',
                label = 'Take this job',
                action = take,
                canInteract = function(player, _, entry) return taken[player.Id] ~= entry.id end,
            },
        },
    }
end

local Jobs = Phone.DefineApp({
    id = 'jobs',
    label = 'Jobs',
    icon = 'taxi',
    list = { title = 'Jobs near you', tabs = { 'Driving', 'Repairs' }, empty = 'No jobs today' },
    entries = {
        job('delivery', 'Delivery', 200, 'Bring a parcel to the airport.', 1),
        job('tow', 'Tow truck', 350, 'A car is stuck on the beach.', 1),
        job('fence', 'Fence', 150, 'The gate of the compound is broken.', 2),
    },
})

Command.Register('jobs', function(player)
    local app = player and player.Phone:FindApp(Jobs)
    if app then app:Open() end
end)

-- Contacts and Messages: entries in the phone's own apps ---------------------------------------

local function fillStockApps(player)
    player.Phone:GetStockApp('contacts'):AddEntry({
        id = 'office',
        label = 'Job office',
        number = '555-0100',
        onCall = function(who, _, entry)
            who.Phone.Call:Start({ name = entry.label, status = 'Nobody answers' })
        end,
        onMessage = function(who)
            who.Phone:GetStockApp('messages'):Open()
        end,
    })
    local messages = player.Phone:GetStockApp('messages')
    messages:AddEntry({
        id = 'office',
        label = 'Job office',
        canWrite = true,
        onWritten = function(_, app, entry, text)
            app:AddMessage(entry.id, { text = text, mine = true })
            app:AddMessage(entry.id, 'Thanks. We will look at it.')
        end,
    })
    messages:AddMessage('office', 'New jobs are in the Jobs app.')
end

-- Every player ------------------------------------------------------------------------------

-- A player spawns more than once; their phone keeps what it was given while they are here.
Player.OnSpawned(function(player)
    if player.Phone:FindApp(Jobs) then return end
    player.Phone:AddApp(Notes, { badge = #notesOf(player) })
    player.Phone:AddApp(Jobs)
    fillStockApps(player)
end)

Player.OnLeft(function(player)
    kept[player.Id], taken[player.Id] = nil, nil
end)
