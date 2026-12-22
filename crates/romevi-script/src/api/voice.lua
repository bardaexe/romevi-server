-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Voice (3.38): how far each player's voice carries, channels whose members hear each other
-- wherever they are, and who hears whom how loud and through which effect. The server's voice
-- relay keeps it all
-- (romevi-server's resources/api/voice.rs); while the server has no voice (no `set
-- voice_radius`) every change answers false, 'unsupported' and nothing is kept. Only the server
-- decides: a game never sets its own range or channel (the in-game half, ingame/api.lua, only
-- changes how that game plays others).
local api, P = ...
local type, ipairs, pairs, sort, tostring = type, ipairs, pairs, table.sort, tostring
local mathtype, tointeger, floor = math.type, math.tointeger, math.floor

local Voice = api.Group('Voice')

-- A range's or a channel's name: 1 to MAX_NAME printable bytes, no spaces.
local MAX_NAME = 64
-- The fewest and most metres a named range carries.
local MIN_RANGE, MAX_RANGE = 1, 1000
-- How a player is in a channel.
local MEMBERSHIPS = { talk = true, radio = true, listen = true }

local function on() return P.voiceRadius ~= nil and P.voiceRadius() ~= nil end

local function name(where, index, value, what)
    api.Arg(where, index, value, 'string', what)
    if #value < 1 or #value > MAX_NAME or not value:match('^[%g]+$') then
        api.Fail("%s: argument %d (%s) must be 1 to %d letters, digits or signs, no spaces, not '%s'",
            where, index, what, MAX_NAME, value)
    end
    return value
end

-- The id of a player who is here, or nil.
local function here(where, player)
    local id = api.PlayerId(player)
    if not id then
        api.Fail("%s: argument 1 (player) must be a Player or a player's id, not %s", where,
            api.ClassOf(player) or type(player))
    end
    if api.Player(id) == nil then return nil end
    return id
end

-- What a change answers: true, or false and why.
local function answer(done)
    if done == nil then return false, 'unsupported' end
    if not done then return false, 'invalid' end
    return true
end

Voice:Function('IsEnabled', function() return on() end)

Voice:Function('GetDefaultRange', function()
    if not P.voiceRadius then return nil end
    return P.voiceRadius()
end)

-- Ranges --------------------------------------------------------------------------------------

Voice:Function('SetRange', function(range, metres)
    local where = 'Voice.SetRange'
    name(where, 1, range, 'name')
    metres = api.Number(where, 2, metres, MIN_RANGE, MAX_RANGE, 'metres')
    if not on() then return false, 'unsupported' end
    return answer(P.voiceSetRange(range, metres))
end)

Voice:Function('RemoveRange', function(range)
    name('Voice.RemoveRange', 1, range, 'name')
    if not on() then return false end
    return P.voiceRemoveRange(range) == true
end)

Voice:Function('GetRange', function(range)
    name('Voice.GetRange', 1, range, 'name')
    if not on() then return nil end
    return (P.voiceRanges() or {})[range]
end)

Voice:Function('GetRanges', function()
    if not on() then return {} end
    return P.voiceRanges() or {}
end)

-- Players -------------------------------------------------------------------------------------

Voice:Function('SetPlayerRange', function(player, range)
    local where = 'Voice.SetPlayerRange'
    local id = here(where, player)
    if range ~= nil then name(where, 2, range, 'range') end
    if not on() then return false, 'unsupported' end
    if not id then return false, 'gone' end
    return answer(P.voiceSetPlayerRange(id, range))
end)

Voice:Function('GetPlayerRange', function(player)
    local id = here('Voice.GetPlayerRange', player)
    if not id or not on() then return nil end
    return P.voicePlayerRange(id)
end)

Voice:Function('SetTransmitting', function(player, transmitting)
    local where = 'Voice.SetTransmitting'
    local id = here(where, player)
    api.Arg(where, 2, transmitting, 'boolean', 'transmitting')
    if not on() then return false, 'unsupported' end
    if not id then return false, 'gone' end
    return answer(P.voiceTransmit(id, transmitting) or nil)
end)

Voice:Function('IsTransmitting', function(player)
    local id = here('Voice.IsTransmitting', player)
    if not id or not on() then return false end
    return P.voiceTransmitting(id)
end)

-- Channels ------------------------------------------------------------------------------------

Voice:Function('JoinChannel', function(player, channel, how)
    local where = 'Voice.JoinChannel'
    local id = here(where, player)
    name(where, 2, channel, 'channel')
    how = api.Arg(where, 3, how, 'string?', 'how') or 'talk'
    if not MEMBERSHIPS[how] then
        api.Fail("%s: argument 3 (how) must be 'talk', 'radio' or 'listen', not '%s'", where, how)
    end
    if not on() then return false, 'unsupported' end
    if not id then return false, 'gone' end
    return answer(P.voiceJoin(id, channel, how))
end)

Voice:Function('LeaveChannel', function(player, channel)
    local where = 'Voice.LeaveChannel'
    local id = here(where, player)
    name(where, 2, channel, 'channel')
    if not id or not on() then return false end
    return P.voiceLeave(id, channel)
end)

Voice:Function('GetPlayerChannels', function(player)
    local id = here('Voice.GetPlayerChannels', player)
    if not id or not on() then return {} end
    return P.voicePlayerChannels(id)
end)

Voice:Function('GetChannelPlayers', function(channel)
    name('Voice.GetChannelPlayers', 1, channel, 'channel')
    if not on() then return {} end
    local ids = P.voiceChannel(channel)
    sort(ids)
    local players = {}
    for _, id in ipairs(ids) do
        local player = api.Player(id)
        if player then players[#players + 1] = player end
    end
    return players
end)

-- Hearing -------------------------------------------------------------------------------------
-- How one player hears another: muted (the server does not send the voice) or at a volume.

-- The loudest a player may be made for another, in percent.
local MAX_VOLUME = 200
-- How loud a player is heard when no resource said otherwise, in percent.
local DEFAULT_VOLUME = 100

-- The ids of a listener and a speaker who are both here, or nil.
local function pair(where, listener, speaker)
    local listenerId, speakerId = api.PlayerId(listener), api.PlayerId(speaker)
    if not listenerId then
        api.Fail("%s: argument 1 (listener) must be a Player or a player's id, not %s", where,
            api.ClassOf(listener) or type(listener))
    end
    if not speakerId then
        api.Fail("%s: argument 2 (speaker) must be a Player or a player's id, not %s", where,
            api.ClassOf(speaker) or type(speaker))
    end
    if api.Player(listenerId) == nil or api.Player(speakerId) == nil then return nil end
    return listenerId, speakerId
end

Voice:Function('SetMuted', function(listener, speaker, muted)
    local where = 'Voice.SetMuted'
    local listenerId, speakerId = pair(where, listener, speaker)
    api.Arg(where, 3, muted, 'boolean', 'muted')
    if not on() then return false, 'unsupported' end
    if not listenerId then return false, 'gone' end
    return answer(P.voiceSetMuted(listenerId, speakerId, muted))
end)

Voice:Function('IsMuted', function(listener, speaker)
    local listenerId, speakerId = pair('Voice.IsMuted', listener, speaker)
    if not listenerId or not on() then return false end
    return P.voiceMuted(listenerId, speakerId)
end)

Voice:Function('SetVolume', function(listener, speaker, percent)
    local where = 'Voice.SetVolume'
    local listenerId, speakerId = pair(where, listener, speaker)
    if mathtype(percent) ~= 'integer' or percent < 0 or percent > MAX_VOLUME then
        api.Fail('%s: argument 3 (percent) must be a whole number from 0 to %d, not %s', where,
            MAX_VOLUME, tostring(percent))
    end
    if not on() then return false, 'unsupported' end
    if not listenerId then return false, 'gone' end
    return answer(P.voiceSetVolume(listenerId, speakerId, percent))
end)

Voice:Function('GetVolume', function(listener, speaker)
    local listenerId, speakerId = pair('Voice.GetVolume', listener, speaker)
    if not listenerId or not on() then return DEFAULT_VOLUME end
    return P.voiceVolume(listenerId, speakerId) or DEFAULT_VOLUME
end)

-- Talking --------------------------------------------------------------------------------------
-- Who is talking: their voice reached the server's relay in the last 300 ms.

Voice:Function('IsTalking', function(player)
    local id = here('Voice.IsTalking', player)
    if not id or not on() then return false end
    return P.voiceTalking(id) == true
end)

Voice:Function('GetTalking', function()
    if not on() then return {} end
    local ids = P.voiceTalkers()
    sort(ids)
    local players = {}
    for _, id in ipairs(ids) do
        local player = api.Player(id)
        if player then players[#players + 1] = player end
    end
    return players
end)

Voice:Function('GetHeardChannels', function(player)
    local id = here('Voice.GetHeardChannels', player)
    if not id or not on() then return {} end
    return P.voiceHeardChannels(id)
end)

Voice:Hook('OnTalkingChanged', {
    from = function(playerId, talking)
        local who = api.Player(playerId)
        if who == nil then return end
        return who, talking == true
    end,
})

-- Channel volumes ------------------------------------------------------------------------------
-- How loud one listener hears one channel, on top of how loud they hear each speaker.

-- The id of a listener argument, or an error.
local function listenerOf(where, listener)
    local id = api.PlayerId(listener)
    if not id then
        api.Fail("%s: argument 1 (listener) must be a Player or a player's id, not %s", where,
            api.ClassOf(listener) or type(listener))
    end
    if api.Player(id) == nil then return nil end
    return id
end

Voice:Function('SetChannelVolume', function(listener, channel, percent)
    local where = 'Voice.SetChannelVolume'
    local id = listenerOf(where, listener)
    name(where, 2, channel, 'channel')
    if mathtype(percent) ~= 'integer' or percent < 0 or percent > MAX_VOLUME then
        api.Fail('%s: argument 3 (percent) must be a whole number from 0 to %d, not %s', where,
            MAX_VOLUME, tostring(percent))
    end
    if not on() then return false, 'unsupported' end
    if not id then return false, 'gone' end
    return answer(P.voiceSetChannelVolume(id, channel, percent))
end)

Voice:Function('GetChannelVolume', function(listener, channel)
    local where = 'Voice.GetChannelVolume'
    local id = listenerOf(where, listener)
    name(where, 2, channel, 'channel')
    if not id or not on() then return DEFAULT_VOLUME end
    return P.voiceChannelVolume(id, channel) or DEFAULT_VOLUME
end)

Voice:Function('GetChannelVolumes', function(listener)
    local id = listenerOf('Voice.GetChannelVolumes', listener)
    if not id or not on() then return {} end
    return P.voiceChannelVolumes(id) or {}
end)

-- Effects --------------------------------------------------------------------------------------
-- How a voice sounds: named sets of numbers for one chain of stages the listeners' games run, and
-- where each applies. The server picks one effect, or none, for each voice each player hears.

-- What each whole number of an effect may be, and what leaves the voice alone (the same bounds as
-- romevi_session::voice_effect). A filter may also be 0: off.
local EFFECT_NUMBERS = {
    highpass = { low = 20, high = 8000, off = true, neutral = 0 },
    lowpass = { low = 100, high = 20000, off = true, neutral = 0 },
    drive = { low = 0, high = 100, neutral = 0 },
    noise = { low = 0, high = 100, neutral = 0 },
    squelch = { low = 0, high = 100, neutral = 0 },
    reverb = { low = 0, high = 100, neutral = 0 },
    room = { low = 0, high = 100, neutral = 50 },
    volume = { low = 0, high = 200, neutral = 100 },
}
-- The least, the most and the even curve of the volume over distance; it travels in hundredths.
local MIN_FADE, MAX_FADE, EVEN_FADE = 0.25, 4, 1
local HUNDREDTHS = 100
-- Which voices a listener's effect is for.
local SCOPES = { near = true, all = true }

-- One whole number of an effect's options, or its neutral value when left out.
local function effectNumber(where, key, value)
    local bounds = EFFECT_NUMBERS[key]
    if value == nil then return bounds.neutral end
    local whole = type(value) == 'number' and tointeger(value)
    if whole and bounds.off and whole == 0 then return 0 end
    if not whole or whole < bounds.low or whole > bounds.high then
        api.Fail('%s: argument 2 (options): %s must be a whole number from %d to %d%s, not %s', where,
            key, bounds.low, bounds.high, bounds.off and ', or 0 for off' or '', tostring(value))
    end
    return whole
end

local function effectFade(where, value)
    if value == nil then value = EVEN_FADE end
    if type(value) ~= 'number' or value ~= value or value < MIN_FADE or value > MAX_FADE then
        api.Fail('%s: argument 2 (options): fade must be a number from %s to %s, not %s', where,
            MIN_FADE, MAX_FADE, tostring(value))
    end
    return floor(value * HUNDREDTHS + 0.5)
end

-- The whole definition a script's options give, every number in its bounds.
local function effectNumbers(where, options)
    api.Arg(where, 2, options, 'table', 'options')
    for key in pairs(options) do
        if key ~= 'fade' and not EFFECT_NUMBERS[key] then
            api.Fail("%s: argument 2 (options): an effect has no '%s'", where, tostring(key))
        end
    end
    local numbers = { fade = effectFade(where, options.fade) }
    for key in pairs(EFFECT_NUMBERS) do numbers[key] = effectNumber(where, key, options[key]) end
    if numbers.highpass > 0 and numbers.lowpass > 0 and numbers.highpass >= numbers.lowpass then
        api.Fail('%s: argument 2 (options): highpass (%d) must be below lowpass (%d)', where,
            numbers.highpass, numbers.lowpass)
    end
    return numbers
end

-- Every effect by name, as scripts read it.
local function definedEffects()
    if not on() then return {} end
    local effects = P.voiceEffects() or {}
    for _, effect in pairs(effects) do effect.fade = effect.fade / HUNDREDTHS end
    return effects
end

Voice:Function('SetEffect', function(effect, options)
    local where = 'Voice.SetEffect'
    name(where, 1, effect, 'name')
    local numbers = effectNumbers(where, options)
    if not on() then return false, 'unsupported' end
    local done, full = P.voiceSetEffect(effect, numbers)
    if full then api.Fail('%s: the server has as many voice effects as it keeps (64)', where) end
    return answer(done)
end)

Voice:Function('RemoveEffect', function(effect)
    name('Voice.RemoveEffect', 1, effect, 'name')
    if not on() then return false end
    return P.voiceRemoveEffect(effect) == true
end)

Voice:Function('GetEffect', function(effect)
    name('Voice.GetEffect', 1, effect, 'name')
    return definedEffects()[effect]
end)

Voice:Function('GetEffects', function() return definedEffects() end)

-- An effect's name, or nil for none.
local function effectOrNone(where, index, effect)
    if effect ~= nil then name(where, index, effect, 'effect') end
    return effect
end

Voice:Function('SetChannelEffect', function(channel, effect)
    local where = 'Voice.SetChannelEffect'
    name(where, 1, channel, 'channel')
    effectOrNone(where, 2, effect)
    if not on() then return false, 'unsupported' end
    local done, full = P.voiceSetChannelEffect(channel, effect)
    if full then api.Fail('%s: as many channels have an effect as the server keeps (1024)', where) end
    return answer(done)
end)

Voice:Function('GetChannelEffect', function(channel)
    name('Voice.GetChannelEffect', 1, channel, 'channel')
    if not on() then return nil end
    return P.voiceChannelEffect(channel)
end)

Voice:Function('SetPlayerEffect', function(player, effect)
    local where = 'Voice.SetPlayerEffect'
    local id = here(where, player)
    effectOrNone(where, 2, effect)
    if not on() then return false, 'unsupported' end
    if not id then return false, 'gone' end
    return answer(P.voiceSetPlayerEffect(id, effect))
end)

Voice:Function('GetPlayerEffect', function(player)
    local id = here('Voice.GetPlayerEffect', player)
    if not id or not on() then return nil end
    return P.voicePlayerEffect(id)
end)

Voice:Function('SetListenerEffect', function(listener, effect, scope)
    local where = 'Voice.SetListenerEffect'
    local id = listenerOf(where, listener)
    effectOrNone(where, 2, effect)
    scope = api.Arg(where, 3, scope, 'string?', 'scope') or 'near'
    if not SCOPES[scope] then
        api.Fail("%s: argument 3 (scope) must be 'near' or 'all', not '%s'", where, scope)
    end
    if not on() then return false, 'unsupported' end
    if not id then return false, 'gone' end
    return answer(P.voiceSetListenerEffect(id, effect, scope))
end)

Voice:Function('GetListenerEffect', function(listener)
    local id = listenerOf('Voice.GetListenerEffect', listener)
    if not id or not on() then return nil end
    return P.voiceListenerEffect(id)
end)

Voice:Function('SetPairEffect', function(listener, speaker, effect)
    local where = 'Voice.SetPairEffect'
    local listenerId, speakerId = pair(where, listener, speaker)
    if effect ~= false then effectOrNone(where, 3, effect) end
    if not on() then return false, 'unsupported' end
    if not listenerId then return false, 'gone' end
    return answer(P.voiceSetPairEffect(listenerId, speakerId, effect))
end)

Voice:Function('GetPairEffect', function(listener, speaker)
    local listenerId, speakerId = pair('Voice.GetPairEffect', listener, speaker)
    if not listenerId or not on() then return nil end
    return P.voicePairEffect(listenerId, speakerId)
end)

Voice:Function('GetHeardEffect', function(listener, speaker, channel)
    local where = 'Voice.GetHeardEffect'
    local listenerId, speakerId = pair(where, listener, speaker)
    if channel ~= nil then name(where, 3, channel, 'channel') end
    if not listenerId or not on() then return nil end
    return P.voiceHeardEffect(listenerId, speakerId, channel)
end)
