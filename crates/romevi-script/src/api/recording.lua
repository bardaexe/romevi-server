-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Recording: a recording of a player's microphone (player:RecordVoice) or of their game
-- (player:RecordScreen), kept by the server as a file of this resource's. Their launcher asked them before
-- they joined, with the reason this resource's manifest gives (`permissions`), and their game records only
-- while they allow it. The script asks with P.record(player, kind, name[, width, fps, kbps, sound]) and
-- P.recordStop(id) (classes/recording.rs); the server answers through the internal hooks
-- romevi:recordStarted (id, name, sound, why there is none), romevi:recordRefused (id, why) and romevi:recordEnded (id, reason,
-- file), then fires Recording.OnEnded. The files are the server's: P.recordingsList(),
-- P.recordingsInfo(name), P.recordingsRead(name, offset, length), P.recordingsDelete(name),
-- P.recordingsUsage() and P.recordingProgress(id) (bytes, seconds and the codec a screen
-- recording's first part named), each giving true and the result, or false and why
-- (crates/romevi-server/src/resources/api/recording.rs).
local api, P = ...
local type, pairs, ipairs = type, pairs, ipairs

local Player = api.Extend('Player')
local Recording = api.Class('Recording', { var = 'recording' })
-- The most bytes one Read gives.
local MOST_READ = 1024 * 1024
-- A screen recording's picture: its most width in pixels, frames a second and bitrate in kbit/s,
-- each least and most (romevi_session::screen).
local WIDTHS, FRAME_RATES, BITRATES = { 320, 1280 }, { 5, 30 }, { 200, 4000 }
local waiting = {}   -- id -> { promise of RecordVoice, the recording's state }, until it started
local live = {}      -- id -> Recording, until it ended
local stops = {}     -- id -> the promise of its Stop
local justEnded = nil -- { id, recording }: the one Recording.OnEnded is fired for next
local listening = false

local function started(id, name, sound, silent)
    local asked = waiting[id]
    if asked == nil then return end
    waiting[id] = nil
    local state = asked.state
    state.name, state.active, state.sound, state.silent = name, true, sound == true, silent
    local recording = Recording:New(state)
    live[id] = recording
    api.Resolve(asked.promise, recording)
end

local function refused(id, why)
    local asked = waiting[id]
    if asked == nil then return end
    waiting[id] = nil
    api.Reject(asked.promise, tostring(why))
end

local function ended(id, _, file)
    local recording = live[id]
    if recording == nil then return end
    live[id] = nil
    local state = api.Data(recording)
    state.active, state.file = false, file
    justEnded = { id = id, recording = recording }
    local stop = stops[id]
    if stop == nil then return end
    stops[id] = nil
    if file then api.Resolve(stop, file) else api.Reject(stop, 'nothing was recorded') end
end

local function listen(where)
    if listening then return end
    listening = true
    api.Listen('romevi:recordStarted', started, where)
    api.Listen('romevi:recordRefused', refused, where)
    api.Listen('romevi:recordEnded', ended, where)
end

-- Runs a primitive of the server's and raises with what it says is wrong.
local function run(where, primitive, ...)
    if not P[primitive] then api.Fail('%s: recordings need the server', where) end
    local ok, result = P[primitive](...)
    if not ok then api.Fail('%s: %s', where, result) end
    return result
end

local VOICE_OPTIONS = { 'name' }
local SCREEN_OPTIONS = { 'name', 'width', 'fps', 'kbps', 'sound' }

-- The options of RecordVoice or RecordScreen (the names `known`), checked: the name.
local function options(where, given, known)
    api.Arg(where, 1, given, 'table?', 'options')
    given = given or {}
    for key in pairs(given) do
        local found = false
        for _, name in ipairs(known) do found = found or key == name end
        if not found then api.Unknown('A recording option', key, known) end
    end
    return api.Arg(where, 1, given.name, 'string?', 'name') or ''
end

-- A whole number option of RecordScreen, checked against its least and most.
local function within(where, given, key, limits)
    local value = api.Arg(where, 1, given[key], 'integer?', key)
    if value and (value < limits[1] or value > limits[2]) then
        api.Fail('%s: %s is %d to %d, not %d', where, key, limits[1], limits[2], value)
    end
    return value
end

-- Asks the server for a recording of `kind` of player `self`; its promise.
local function record(self, where, kind, word, name, ...)
    if not P.record then api.Fail('%s: recordings need the server', where) end
    local id, why = P.record(self.Id, kind, name, ...)
    if not id then api.Fail('%s: %s', where, why) end
    listen(where)
    local promise = api.NewPromise()
    waiting[id] = { promise = promise, state = { id = id, player = self.Id, kind = word } }
    return promise
end

Player:Method('RecordVoice', function(self, given)
    local where = 'player:RecordVoice'
    api.Permitted(where, 'microphone')
    return record(self, where, 'microphone', 'voice', options(where, given, VOICE_OPTIONS))
end)

Player:Method('RecordScreen', function(self, given)
    local where = 'player:RecordScreen'
    api.Permitted(where, 'screen')
    local name = options(where, given, SCREEN_OPTIONS)
    given = given or {}
    local width = within(where, given, 'width', WIDTHS)
    local fps = within(where, given, 'fps', FRAME_RATES)
    local kbps = within(where, given, 'kbps', BITRATES)
    local sound = api.Arg(where, 1, given.sound, 'boolean?', 'sound')
    return record(self, where, 'screen', 'screen', name, width, fps, kbps, sound ~= false)
end)

Recording:Property('Id', function(self) return api.Data(self).id end)
Recording:Property('Player', function(self) return api.Player(api.Data(self).player) end)
Recording:Property('Kind', function(self) return api.Data(self).kind end)
Recording:Property('Name', function(self) return api.Data(self).name end)
Recording:Property('Sound', function(self) return api.Data(self).sound end)
Recording:Property('SilentReason', function(self) return api.Data(self).silent end)
Recording:Property('Active', function(self) return api.Data(self).active end)

Recording:Method('Stop', function(self)
    local state = api.Data(self)
    local promise = api.NewPromise()
    if not state.active then
        if state.file then api.Resolve(promise, state.file) else api.Reject(promise, 'nothing was recorded') end
        return promise
    end
    if stops[state.id] == nil then
        stops[state.id] = promise
        P.recordStop(state.id)
    else
        promise = stops[state.id]
    end
    return promise
end)

-- How much it has kept: as it goes, then what its file says.
local function progress(self)
    local state = api.Data(self)
    if state.active and P.recordingProgress then
        local ok, bytes, seconds = P.recordingProgress(state.id)
        if ok and bytes then return bytes, seconds end
    end
    local file = state.file
    if file then return file.bytes, file.seconds end
    return 0, 0
end

Recording:Method('GetBytes', function(self)
    local bytes = progress(self)
    return bytes
end)

Recording:Method('GetSeconds', function(self)
    local _, seconds = progress(self)
    return seconds
end)

-- The codec it is in: 'opus' for the voice; for the screen what its first part named ('h264',
-- or 'mjpeg' on a PC without an H.264 encoder), nil until that part arrived, then its file's.
Recording:Method('GetCodec', function(self)
    local state = api.Data(self)
    if state.kind == 'voice' then return 'opus' end
    if state.active and P.recordingProgress then
        local ok, bytes, _, codec = P.recordingProgress(state.id)
        if ok and bytes then return codec end
    end
    local file = state.file
    if file then return file.codec end
    return nil
end)

Recording:Function('List', function()
    return run('Recording.List', 'recordingsList')
end)

Recording:Function('GetInfo', function(name)
    local where = 'Recording.GetInfo'
    api.Arg(where, 1, name, 'string', 'name')
    return run(where, 'recordingsInfo', name)
end)

Recording:Function('Read', function(name, offset, length)
    local where = 'Recording.Read'
    api.Arg(where, 1, name, 'string', 'name')
    offset = api.Arg(where, 2, offset, 'integer?', 'offset') or 0
    length = api.Arg(where, 3, length, 'integer?', 'length') or MOST_READ
    if offset < 0 then api.Fail('%s: argument 2 (offset) must not be below 0, not %d', where, offset) end
    if length < 1 or length > MOST_READ then
        api.Fail('%s: argument 3 (length) is 1 to %d bytes, not %d', where, MOST_READ, length)
    end
    return run(where, 'recordingsRead', name, offset, length)
end)

Recording:Function('Delete', function(name)
    local where = 'Recording.Delete'
    api.Arg(where, 1, name, 'string', 'name')
    return run(where, 'recordingsDelete', name)
end)

Recording:Function('GetUsage', function()
    return run('Recording.GetUsage', 'recordingsUsage')
end)

Recording:Hook('OnEnded', {
    from = function(id, reason, file)
        if type(justEnded) ~= 'table' or justEnded.id ~= id then return end
        local recording = justEnded.recording
        justEnded = nil
        return recording, reason, file
    end,
})
