-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The server side of the chat.
--
--   Key.OnPressed('T', fn)          a player wants to type: their page gets the keyboard
--   Nui.OnCallback('send', fn)      the page sends what they typed: a command or a line for all
--   Command.OnReply(fn)             what a command answers its player shows in their page only
--   Resource.Export('Send', fn)     other resources write lines: Send(target, author, text)
--   Resource.Export('Clear', fn)    and clear the page: Clear(target)
--
-- `target` is a Player, a list of players, or nil for everyone.

-- The key that opens the line.
local OPEN_KEY = 'T'
-- The longest line, in bytes, after the spaces around it are cut.
local MAX_BYTES = 256
-- At most this many lines from one player...
local MAX_LINES = 5
-- ...within this many milliseconds.
local WINDOW_MS = 10000

-- When each player sent their last lines (Timer.Now() milliseconds), oldest first.
local sentAt = {}

-- The text without the spaces around it.
local function trim(text)
    return (text:gsub('^%s+', ''):gsub('%s+$', ''))
end

-- Whether `player` may send one more line at `now` (milliseconds); counted when they may.
local function withinLimit(player, now)
    local kept = {}
    for _, at in ipairs(sentAt[player] or {}) do
        if now - at < WINDOW_MS then kept[#kept + 1] = at end
    end
    local allowed = #kept < MAX_LINES
    if allowed then kept[#kept + 1] = now end
    sentAt[player] = kept
    return allowed
end

-- The players a target names: a Player, or a list of players.
local function playersOf(target)
    if Player.Is(target) then return { target } end
    return target
end

-- Send `message` to the pages of `target`'s players, or to everyone's for nil.
local function deliver(target, message)
    if target == nil then
        Nui.SendAll(message)
        return
    end
    for _, player in ipairs(playersOf(target)) do
        Nui.Send(player, message)
    end
end

-- Show a line. `author` nil is the server's own line.
local function send(target, author, text)
    deliver(target, { action = 'line', author = author, text = tostring(text) })
end

local function notice(player, text)
    Nui.Send(player, { action = 'notice', text = text })
end

local function close(player)
    Nui.Send(player, { action = 'close' })
    Nui.SetFocus(player, false)
end

Key.OnPressed(OPEN_KEY, function(player)
    Nui.Send(player, { action = 'open' })
    Nui.SetFocus(player, true)
end)

Nui.OnCallback('send', function(player, data)
    close(player)
    local text = trim(tostring(type(data) == 'table' and data.text or ''))
    if text == '' then return { sent = false } end
    if #text > MAX_BYTES then
        notice(player, ('That line is longer than %d bytes.'):format(MAX_BYTES))
        return { sent = false }
    end
    if not withinLimit(player, Timer.Now()) then
        notice(player, ('At most %d lines in %d seconds.'):format(MAX_LINES, WINDOW_MS // 1000))
        return { sent = false }
    end
    if text:sub(1, 1) == '/' then
        -- The server's own commands (/status) work once the owner allows this resource console.chat.
        player:RunCommand(text:sub(2))
    else
        send(nil, player.Name, text)
    end
    return { sent = true }
end)

Nui.OnCallback('close', function(player)
    close(player)
    return { closed = true }
end)

-- The player held Escape and took the keyboard back: the line is closed.
Nui.OnFocusLost(function(player)
    Nui.Send(player, { action = 'close' })
end)

-- What a command answers the player who ran it: in their page only.
Command.OnReply(function(player, text)
    send(player, nil, text)
end)

Player.OnLeft(function(player)
    sentAt[player] = nil
end)

Resource.Export('Send', function(target, author, text)
    send(target, author and tostring(author) or nil, text)
end)

Resource.Export('Clear', function(target)
    deliver(target, { action = 'clear' })
end)
