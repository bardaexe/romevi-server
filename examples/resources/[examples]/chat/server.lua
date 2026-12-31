-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The server side of the chat.
--
--   Key.OnPressed('T', fn)          a player wants to type: their page gets the keyboard
--   Nui.OnCallback('send', fn)      the page sends what they typed: a command or a line for all
--   Command.OnReply(fn)             what a command answers its player shows in their page only
--   Resource.Export('Send', fn)     other resources write lines: Send(target, author, text)
--   Resource.Export('Clear', fn)    and clear the page: Clear(target)
--   Resource.Export('Check', fn)    and hold lines back: Check(name, fn)
--
-- `target` is a Player, a list of players, or nil for everyone.
--
-- A check is `fn(player, text)`, run for each line to everyone (not for commands, not for what
-- other resources send) once it is within the limits: nothing or `true` lets it pass, `false`
-- holds it back, `false, reason` holds it back and tells its player `Not sent: <reason>`. Each
-- resource keeps up to MAX_CHECKS by name; `Check(name, nil)` removes one. A check that fails
-- lets the line pass and is reported once; a resource's checks go when it stops.

-- The key that opens the line.
local OPEN_KEY = 'T'
-- The longest line, in bytes, after the spaces around it are cut.
local MAX_BYTES = 256
-- At most this many lines from one player...
local MAX_LINES = 5
-- ...within this many milliseconds.
local WINDOW_MS = 10000
-- The most checks one resource keeps.
local MAX_CHECKS = 8
-- The longest reason a check gives, in bytes; the rest is cut.
local MAX_REASON_BYTES = 200
-- The bytes that continue a character of UTF-8 (0x80 to 0xBF): a cut never stops before one.
local CONTINUATION_FIRST, CONTINUATION_LAST = 0x80, 0xBF
-- What an export call says when the resource that passed the function has stopped.
local CALLBACK_STOPPED = 'export callback resource stopped'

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

-- Each resource's checks, in the order it gave them: { name, fn, reported }.
local checks = {}
-- The resources with checks, in the order they first gave one.
local checkers = {}

-- Where check `name` stands in `list`, or nil.
local function checkAt(list, name)
    for index, check in ipairs(list) do
        if check.name == name then return index end
    end
end

-- Resource `owner` gives no checks any more.
local function forgetAll(owner)
    checks[owner] = nil
    for index, checker in ipairs(checkers) do
        if checker == owner then
            table.remove(checkers, index)
            return
        end
    end
end

-- Resource `owner` no longer has check `name`.
local function forget(owner, name)
    local list = checks[owner]
    if list == nil then return end
    local index = checkAt(list, name)
    if index ~= nil then table.remove(list, index) end
    if #list == 0 then forgetAll(owner) end
end

-- `text` cut to at most `limit` bytes, never inside a character.
local function cut(text, limit)
    if #text <= limit then return text end
    local stop = limit
    while stop > 0 do
        local following = text:byte(stop + 1)
        if following < CONTINUATION_FIRST or following > CONTINUATION_LAST then break end
        stop = stop - 1
    end
    return text:sub(1, stop)
end

-- Give, replace (same name) or remove (`fn` nil) the calling resource's check `name`.
local function setCheck(name, fn)
    local owner = Resource.GetCaller()
    if owner == nil then error("chat: Check is called through Resource.Import('chat')", 0) end
    if type(name) ~= 'string' or name == '' then error('chat: Check needs a name', 0) end
    if fn ~= nil and type(fn) ~= 'function' then error('chat: Check takes a function or nil', 0) end
    if fn == nil then return forget(owner, name) end
    local list = checks[owner] or {}
    local index = checkAt(list, name)
    if index == nil and #list >= MAX_CHECKS then
        error(('chat: a resource has at most %d checks'):format(MAX_CHECKS), 0)
    end
    if checks[owner] == nil then
        checks[owner] = list
        checkers[#checkers + 1] = owner
    end
    list[index or #list + 1] = { name = name, fn = fn, reported = false }
end

-- What one check says of a line: held (true or false) and the reason. A check that fails lets
-- it pass; one whose resource has stopped is dropped.
local function verdict(owner, check, player, text)
    local ok, passes, reason = pcall(check.fn, player, text)
    if ok then return passes == false, reason end
    local why = tostring(passes)
    if why:find(CALLBACK_STOPPED, 1, true) then
        forget(owner, check.name)
    elseif not check.reported then
        check.reported = true
        print(("%s's check '%s' failed, so lines pass it: %s"):format(owner, check.name, why))
    end
    return false
end

-- Whether a line is held back, and the reason its player is told (nil: none). The first check
-- that holds it wins. The lists are copied first: a check that is dropped leaves them meanwhile.
local function held(player, text)
    for _, owner in ipairs({ table.unpack(checkers) }) do
        for _, check in ipairs({ table.unpack(checks[owner] or {}) }) do
            local hold, reason = verdict(owner, check, player, text)
            if hold then return true, reason end
        end
    end
    return false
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
        return { sent = true }
    end
    local hold, reason = held(player, text)
    if hold then
        if reason ~= nil then
            notice(player, 'Not sent: ' .. cut(tostring(reason), MAX_REASON_BYTES))
        end
        return { sent = false }
    end
    send(nil, player.Name, text)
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

Resource.Export('Check', setCheck)

-- A resource that stops takes its checks with it.
Resource.OnStopping(function(name)
    forgetAll(name)
end)
