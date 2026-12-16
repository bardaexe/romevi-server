-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Command (3.16): commands the console and players run.
local api, P = ...
local pairs, ipairs, tonumber, type, tostring, getmetatable, rawget =
    pairs, ipairs, tonumber, type, tostring, getmetatable, rawget

local Command = api.Group('Command')

-- What a handler returned is its answer to whoever ran the command: a string, a number, or a
-- value with `__tostring` (an object, a vector). Nil answers nothing; anything else is a mistake.
local function answer(name, source, value)
    if value == nil then return end
    local text
    local kind = type(value)
    if kind == 'string' or kind == 'number' then
        text = tostring(value)
    else
        local meta = getmetatable(value)
        if type(meta) == 'table' and rawget(meta, '__tostring') ~= nil then text = tostring(value) end
    end
    if type(text) ~= 'string' then
        api.Fail("Command '%s': its handler returned %s; return text to answer whoever ran it, or nothing",
            name, api.ClassOf(value) and ('a ' .. api.ClassOf(value)) or ('a ' .. kind))
    end
    if text ~= '' then P.reply(source, text) end
end

-- The Player who has this id, or nil. The Player class sets it; until then a command's player is
-- nil and a 'player' parameter arrives as the id.
api.Player = api.Player or function() return nil end

local KEYS = { 'restricted', 'help', 'params', 'options' }

Command:Function('Register', function(name, handler, options)
    api.Arg('Command.Register', 1, name, 'string', 'name')
    api.Arg('Command.Register', 2, handler, 'function', 'handler')
    options = api.Arg('Command.Register', 3, options, 'table?', 'options') or {}
    for key in pairs(options) do
        local known = false
        for _, allowed in ipairs(KEYS) do known = known or key == allowed end
        if not known then api.Unknown('Command.Register options', key, KEYS) end
    end
    local params = options.params or {}
    local spec
    if options.help ~= nil or options.params ~= nil or options.options ~= nil then
        spec = { help = options.help, params = options.params, options = options.options }
    end
    local function run(source, args, raw, flags)
        for i, param in ipairs(params) do
            if param.type == 'player' and args[i] ~= nil then
                local id = tonumber(args[i])
                args[i] = api.Player(id) or id
            end
        end
        answer(name, source, (handler(source ~= 0 and api.Player(source) or nil, args, raw, flags)))
    end
    local ok, why = P.registerCommand(name, run, options.restricted == true, spec)
    if not ok then api.Fail('Command.Register: %s', why) end
end)

-- A command a player ran has something to tell them; a chat resource shows it.
Command:Hook('OnReply', { from = function(id, text)
    local player = api.Player(id)
    if player and type(text) == 'string' then return player, text end
end })

Command:Function('Run', function(line)
    api.Arg('Command.Run', 1, line, 'string', 'line')
    local ok, why = P.runCommand(line)
    if not ok then api.Fail('Command.Run: %s', why) end
    return true
end)
