-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- PauseMenu (3.43): the game's own entries in its pause (Esc) menu, the few a resource may hide or
-- give other words, and what a player's game can do of all this. The server keeps the changes
-- (`P.ui`) and gives them back when the resource stops.
local api, P = ...
local pairs = pairs

local PauseMenu = api.Group('PauseMenu')
local MAX_LABEL = 40

local function ui(where)
    local found = P.ui
    if not found then api.Fail('%s: the pause menu needs the server', where) end
    return found
end

PauseMenu:Function('GetGameEntries', function()
    return ui('PauseMenu.GetGameEntries').pauseGameNames()
end)

PauseMenu:Function('SetGameEntry', function(name, options)
    local where = 'PauseMenu.SetGameEntry'
    api.Arg(where, 1, name, 'string', 'name')
    api.Arg(where, 2, options, 'table', 'options')
    for key in pairs(options) do
        if key ~= 'hidden' and key ~= 'label' then api.Unknown('A game entry option', key, { 'hidden', 'label' }) end
    end
    local hidden = api.Arg(where, 2, options.hidden, 'boolean?', 'hidden') == true
    local label = api.Arg(where, 2, options.label, 'string?', 'label')
    if label and (#label < 1 or #label > MAX_LABEL) then
        api.Fail('%s: argument 2 (label) must be 1 to %d bytes, not %d', where, MAX_LABEL, #label)
    end
    local ok, why = ui(where).pauseGameSet(name, hidden, label)
    if ok then return true end
    return false, why
end)

PauseMenu:Function('GetGameEntry', function(name)
    local where = 'PauseMenu.GetGameEntry'
    return ui(where).pauseGameGet(api.Arg(where, 1, name, 'string', 'name'))
end)

PauseMenu:Function('ResetGameEntries', function()
    return ui('PauseMenu.ResetGameEntries').pauseGameReset()
end)

PauseMenu:Function('IsSupportedFor', function(player)
    local where = 'PauseMenu.IsSupportedFor'
    api.Arg(where, 1, player, 'Player', 'player')
    return ui(where).pauseSupport(player.Id)
end)
