-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- ROME VI: which globals each Lua file of a resource finds, for LuaLS (Lua.runtime.plugin).
--
-- LuaLS gives every file of a workspace the same globals; ROME VI does not. A resource's scripts
-- have the server's globals, which the library gives as globals. The body of an in-game
-- function, `InGameFunction(function(...) <body> end)`, runs in a player's game: this plugin
-- starts it with `local _ENV = _INGAME;`, so its names are the in-game globals. manifest.lua
-- has its own words, which the ROME VI extension checks: LuaLS does not report them as
-- undefined.
--
-- The text is only changed for LuaLS's analysis; the file on disk is never touched.
-- Installed by the ROME VI extension; it is rewritten when the extension updates.

local furi = require 'file-uri'

local INGAME = ' local _ENV = _INGAME;'
local MANIFEST = '---@diagnostic disable: undefined-global, lowercase-global\n'

--- Where each in-game function body starts: just after `InGameFunction(function(...)`.
local function inGameBodies(text)
    local positions = {}
    local i, n = 1, #text
    while i <= n do
        local c = text:sub(i, i)
        if c == '-' and text:sub(i, i + 1) == '--' then
            local level = text:match('^%[(=*)%[', i + 2)
            if level then
                local close = text:find(']' .. level .. ']', i + 2, true)
                i = close and close + #level + 2 or n + 1
            else
                local eol = text:find('\n', i, true)
                i = eol or n + 1
            end
        elseif c == '"' or c == "'" then
            local j = i + 1
            while j <= n do
                local d = text:sub(j, j)
                if d == '\\' then
                    j = j + 2
                elseif d == c or d == '\n' then
                    break
                else
                    j = j + 1
                end
            end
            i = j + 1
        elseif c == '[' and text:match('^%[=*%[', i) then
            local level = text:match('^%[(=*)%[', i)
            local close = text:find(']' .. level .. ']', i, true)
            i = close and close + #level + 2 or n + 1
        elseif c:match('[%a_]') then
            local word = text:match('^[%w_]+', i)
            local before = i > 1 and text:sub(i - 1, i - 1) or ''
            if word == 'InGameFunction' and not before:match('[%w_%.:]') then
                local params = text:match('^InGameFunction%s*%(%s*function%s*()%b()', i)
                if params then
                    local close = text:match('^%b()()', params)
                    if close then
                        positions[#positions + 1] = close
                    end
                end
            end
            i = i + #word
        else
            i = i + 1
        end
    end
    return positions
end

---@param uri string
---@param text string
function OnSetText(uri, text)
    local ok, path = pcall(furi.decode, uri)
    if not ok or not path then return nil end
    local name = path:gsub('\\', '/'):match('[^/]*$')
    if name == 'manifest.lua' then
        return { { start = 1, finish = 0, text = MANIFEST } }
    end
    local diffs = {}
    for _, at in ipairs(inGameBodies(text)) do
        diffs[#diffs + 1] = { start = at, finish = at - 1, text = INGAME }
    end
    if #diffs == 0 then return nil end
    return diffs
end
