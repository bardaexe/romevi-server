-- Command (3.16): commands the console and players run.
local api, P = ...
local pairs, ipairs, tonumber, type = pairs, ipairs, tonumber, type

local Command = api.Group('Command')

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
        return handler(source ~= 0 and api.Player(source) or nil, args, raw, flags)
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
