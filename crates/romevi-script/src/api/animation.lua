-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- player:PlayAnimation, player:StopAnimation, player:IsPlayingAnimation and
-- player:GetAnimation: a clip on a player's ped, played by their own game and shown by every
-- other. The server keeps one animation a player (`P.setPlayerAnimation`,
-- `P.stopPlayerAnimation`, `P.playerAnimation`: the server's `player/animation.rs`); without
-- them (the runtime's own tests) every call raises.
local api, P = ...
local type, pairs, ipairs, mathtype = type, pairs, ipairs, math.type

local Player = api.Extend('Player')

-- The longest dictionary or clip name (the session's MAX_ANIMATION_TEXT): the game's longest
-- dictionary name is 120 characters, its longest clip name 108.
local MAX_NAME = 128
-- The longest an animation may be given to play, in milliseconds: an hour.
local MAX_DURATION = 3600000
-- The fastest rate, either way: ten times the clip's own speed.
local MAX_RATE = 10
-- The game's animation flag that loops a clip (`eAnimFlags` bit 0, which sets the task's
-- looping flag).
local LOOPING = 1
-- How long a clip blends in and out when the script does not say, in milliseconds: what the
-- game's own scripts give most often (the session's DEFAULT_BLEND_MS).
local DEFAULT_BLEND = 125
-- The longest blend in or out, in milliseconds (the session's MAX_BLEND_MS).
local MAX_BLEND = 10000
local OPTIONS = {
    'loop', 'duration', 'rate', 'startPhase', 'flags', 'aiFlags', 'ikFlags', 'blendInDuration',
    'blendOutDuration', 'filter',
}
local LAST_FLAGS = 0xFFFFFFFF
-- The longest bone filter name.
local MAX_FILTER_NAME = 64
-- The lowest 32-bit hash given as a signed integer.
local FIRST_SIGNED_HASH = -2147483648

local function server(where)
    if not P.setPlayerAnimation then api.Fail("%s: players' animations need the server", where) end
end

local function name(where, index, value, what)
    api.Arg(where, index, value, 'string', what)
    if #value < 1 or #value > MAX_NAME or value:find('[^\33-\126]') then
        api.Fail('%s: argument %d (%s) is 1 to %d printable characters without spaces', where, index,
            what, MAX_NAME)
    end
    return value
end

local function flags(where, value, what)
    if value == nil then return 0 end
    if mathtype(value) ~= 'integer' or value < 0 or value > LAST_FLAGS then
        api.Fail('%s: options.%s is a whole number from 0 to %d', where, what, LAST_FLAGS)
    end
    return value
end

local function blend(where, value, what)
    if value == nil then return DEFAULT_BLEND end
    if mathtype(value) ~= 'integer' or value < 0 or value > MAX_BLEND then
        api.Fail('%s: options.%s is 0 to %d milliseconds', where, what, MAX_BLEND)
    end
    return value
end

-- A bone filter's name or its 32-bit hash, as the hash; 0 for none. What the game does with it is
-- an unverified reading (not yet seen in the game). Also ped:PlayAnimation's.
api.AnimationFilter = api.AnimationFilter or function(where, value)
    if value == nil then return 0 end
    if type(value) == 'string' then
        if #value < 1 or #value > MAX_FILTER_NAME then
            api.Fail('%s: options.filter is a name of 1 to %d bytes', where, MAX_FILTER_NAME)
        end
        return P.hashOf(value)
    end
    if mathtype(value) ~= 'integer' or value < FIRST_SIGNED_HASH or value > LAST_FLAGS then
        api.Fail('%s: options.filter is a bone filter\'s name or its 32-bit hash', where)
    end
    return value & LAST_FLAGS
end

local function number(where, value, what, low, high, default)
    if value == nil then return default end
    if type(value) ~= 'number' or value ~= value or value < low or value > high then
        api.Fail('%s: options.%s is a number from %s to %s', where, what, low, high)
    end
    return value + 0.0
end

-- The options of an animation, checked: what `P.setPlayerAnimation` takes.
local function options(where, given)
    given = api.Arg(where, 3, given, 'table?', 'options') or {}
    for key in pairs(given) do
        local known = false
        for _, allowed in ipairs(OPTIONS) do known = known or key == allowed end
        if not known then api.Unknown('player:PlayAnimation options', key, OPTIONS) end
    end
    if given.loop ~= nil and type(given.loop) ~= 'boolean' then
        api.Fail('%s: options.loop is true or false', where)
    end
    local animFlags = flags(where, given.flags, 'flags')
    if given.loop then animFlags = animFlags | LOOPING end
    local duration = given.duration
    if duration == nil then
        duration = -1
    elseif mathtype(duration) ~= 'integer' or duration < 1 or duration > MAX_DURATION then
        api.Fail('%s: options.duration is 1 to %d milliseconds', where, MAX_DURATION)
    end
    local rate = number(where, given.rate, 'rate', -MAX_RATE, MAX_RATE, 1.0)
    if rate == 0 then api.Fail('%s: options.rate must not be 0', where) end
    return {
        flags = animFlags,
        aiFlags = flags(where, given.aiFlags, 'aiFlags'),
        ikFlags = flags(where, given.ikFlags, 'ikFlags'),
        blendInDuration = blend(where, given.blendInDuration, 'blendInDuration'),
        blendOutDuration = blend(where, given.blendOutDuration, 'blendOutDuration'),
        filter = api.AnimationFilter(where, given.filter),
        duration = duration,
        rate = rate,
        phase = number(where, given.startPhase, 'startPhase', 0, 1, 0.0),
    }
end

Player:Method('PlayAnimation', function(self, dictionary, clip, given)
    local where = 'player:PlayAnimation'
    name(where, 1, dictionary, 'dictionary')
    name(where, 2, clip, 'clip')
    local chosen = options(where, given)
    server(where)
    local id = api.Data(self).id
    if not P.playerSpawned(id) then return false, 'not-spawned' end
    P.setPlayerAnimation(id, dictionary, clip, chosen)
    return true
end)

Player:Method('StopAnimation', function(self)
    server('player:StopAnimation')
    return P.stopPlayerAnimation(api.Data(self).id)
end)

Player:Method('GetAnimation', function(self)
    server('player:GetAnimation')
    return P.playerAnimation(api.Data(self).id)
end)

Player:Method('IsPlayingAnimation', function(self, dictionary, clip)
    local where = 'player:IsPlayingAnimation'
    if dictionary ~= nil then name(where, 1, dictionary, 'dictionary') end
    if clip ~= nil then name(where, 2, clip, 'clip') end
    server(where)
    local playing, playingClip = P.playerAnimation(api.Data(self).id)
    if not playing then return false end
    return (dictionary == nil or dictionary == playing) and (clip == nil or clip == playingClip)
end)
