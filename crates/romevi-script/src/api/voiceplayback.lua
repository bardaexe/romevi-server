-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- VoicePlayback: a voice recording of this resource's (Recording) played to players through
-- the voice relay, placed in the world or straight to chosen players, as a speaker no player
-- is. The server plays it (P.voicePlay(name, options) -> id or nil, why; P.voiceStopPlayback(id);
-- P.voicePlaying(id); crates/romevi-server/src/resources/api/voiceplayback.rs) and fires
-- VoicePlayback.OnEnded (id, reason) when one ends.
local api, P = ...
local type, pairs, ipairs = type, pairs, ipairs

local VoicePlayback = api.Class('VoicePlayback', { var = 'playback' })
local mine = {}   -- id -> VoicePlayback, this resource's, until it ended
local OPTIONS = { 'players', 'position', 'range', 'bucket', 'effect', 'volume', 'from', 'recordable' }

-- The options as the server takes them.
local function asked(where, options)
    api.Arg(where, 2, options, 'table', 'options')
    local known = {}
    for _, name in ipairs(OPTIONS) do known[name] = true end
    for key in pairs(options) do
        if not known[key] then api.Unknown('A playback option', key, OPTIONS) end
    end
    local out = {
        range = api.Arg(where, 2, options.range, 'number?', 'range'),
        bucket = api.Arg(where, 2, options.bucket, 'integer?', 'bucket'),
        effect = api.Arg(where, 2, options.effect, 'string?', 'effect'),
        volume = api.Arg(where, 2, options.volume, 'integer?', 'volume'),
        from = api.Arg(where, 2, options.from, 'number?', 'from'),
        recordable = api.Arg(where, 2, options.recordable, 'boolean?', 'recordable'),
    }
    if options.players ~= nil then
        if type(options.players) ~= 'table' then api.Fail('%s: players must be a list of players', where) end
        out.players = {}
        for i, player in ipairs(options.players) do
            out.players[i] = api.PlayerId(player)
            if not out.players[i] then api.Fail('%s: players[%d] is not a player', where, i) end
        end
    elseif options.position ~= nil then
        local position = options.position
        out.x, out.y, out.z = position.x or position[1], position.y or position[2], position.z or position[3]
    else
        api.Fail('%s: give players or a position', where)
    end
    return out
end

VoicePlayback:Function('Play', function(name, options)
    local where = 'VoicePlayback.Play'
    api.Arg(where, 1, name, 'string', 'name')
    local wanted = asked(where, options)
    if not P.voicePlay then api.Fail('%s: playbacks need the server', where) end
    local id, why = P.voicePlay(name, wanted)
    if not id then api.Fail('%s: %s', where, why) end
    local playback = VoicePlayback:New({ id = id, name = name })
    mine[id] = playback
    return playback
end)

VoicePlayback:Property('Id', function(self) return api.Data(self).id end)
VoicePlayback:Property('Name', function(self) return api.Data(self).name end)
VoicePlayback:Property('Active', function(self) return P.voicePlaying(api.Data(self).id) end)

VoicePlayback:Method('Stop', function(self)
    return P.voiceStopPlayback(api.Data(self).id)
end)

VoicePlayback:Hook('OnEnded', {
    from = function(id, reason)
        local playback = mine[id]
        if playback == nil then return end
        mine[id] = nil
        return playback, reason
    end,
})
