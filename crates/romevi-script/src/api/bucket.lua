-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Bucket (3.7): routing buckets, separate copies of the world. One object per number: a bucket
-- needs no creating, and the number is the bucket, so the same object comes back after a bucket
-- closed and opened again.
--
-- The server registers the primitives (crates/romevi-server/src/resources/buckets.rs); without
-- one (the runtime's own tests) every call that needs it raises.
--
-- For the classes of other files:
--   api.Bucket(number)                  the Bucket object of a number
--   api.AsBucket(where, index, value)   a `bucket` argument (a Bucket or its number): the number
--   P.playerBucket(id), P.setPlayerBucket(id, number), P.entityBucket(id),
--   P.setEntityBucket(id, number)       for player:GetBucket/SetBucket, entity:GetBucket/SetBucket
local api, P = ...
local type, ipairs, mathtype = type, ipairs, math.type

local Bucket = api.Class('Bucket', { var = 'bucket' })
local LAST = 4294967295
-- The longest a change of weather takes, in seconds (the server's limit).
local MAX_WEATHER_CHANGE = 600
-- The fastest a bucket's clock runs, times real time: a game day in a real minute (the server's
-- limit).
local MAX_TIME_SPEED = 1440
-- The most steps a weather plan has, and the most game hours it lasts in all (the server's
-- limits).
local MAX_PLAN_STEPS = 48
local MAX_PLAN_HOURS = 168

local function server(where)
    if not P.bucketList then api.Fail('%s: routing buckets need the server', where) end
end

local function make(number) return Bucket:New({ id = number }) end

function api.Bucket(number) return Bucket:Cached(number, make) end

function api.AsBucket(where, index, value)
    if api.Is(value, 'Bucket') then return api.Data(value).id end
    if mathtype(value) == 'float' and value == value // 1 then value = math.tointeger(value) or value end
    if mathtype(value) ~= 'integer' then
        api.Arg(where, index, value, 'Bucket', 'bucket')
    end
    if value < 0 or value > LAST then
        api.Fail('%s: argument %d (bucket) is a number from 0 to %d, not %d', where, index, LAST, value)
    end
    return value
end

local function id(self) return api.Data(self).id end

-- Bucket 0 never closes: asking it to is a mistake.
local function notZero(self, where)
    if id(self) == 0 then
        api.Fail('%s: not on bucket 0, the default world: it never closes', where)
    end
end

-- A setter of a bucket's sky asked the server: the server refuses bucket 0's while its weather
-- and time are the server's (`resources_set_weather_time` off), which is a mistake that raises.
local function asked(where, ok, why)
    if not ok then api.Fail('%s: %s', where, why) end
    return true
end

Bucket:Function('Get', function(number)
    return api.Bucket(api.AsBucket('Bucket.Get', 1, number))
end)

Bucket:Function('All', function()
    server('Bucket.All')
    local list = {}
    for i, number in ipairs(P.bucketList()) do list[i] = api.Bucket(number) end
    return list
end)

Bucket:Property('Id', id)

Bucket:Method('IsOpen', function(self)
    server('bucket:IsOpen')
    return P.bucketOpen(id(self))
end)

Bucket:Method('GetPlayers', function(self)
    server('bucket:GetPlayers')
    local list = {}
    for _, player in ipairs(P.bucketPlayers(id(self))) do
        -- The connected Player of each id (player.lua); one the resources are not told of yet
        -- (a game still joining) is left out.
        list[#list + 1] = api.Player(player)
    end
    return list
end)

Bucket:Method('SetPopulationEnabled', function(self, enabled)
    api.Arg('bucket:SetPopulationEnabled', 1, enabled, 'boolean', 'enabled')
    server('bucket:SetPopulationEnabled')
    P.bucketPopulation(id(self), enabled)
    return true
end)

local MODES = { 'inactive', 'relaxed', 'strict' }

Bucket:Method('SetEntityLockdown', function(self, mode)
    api.Arg('bucket:SetEntityLockdown', 1, mode, 'string', 'mode')
    local known = false
    for _, word in ipairs(MODES) do known = known or word == mode end
    if not known then
        api.Fail("bucket:SetEntityLockdown: argument 1 (mode) is 'inactive', 'relaxed' or 'strict', not '%s'", mode)
    end
    server('bucket:SetEntityLockdown')
    P.bucketLockdown(id(self), mode)
    return true
end)

Bucket:Method('GetWeather', function(self)
    server('bucket:GetWeather')
    local weather = P.bucketWeather(id(self))
    if weather == 0 then return nil end
    return weather
end)

-- A weather by name or 32-bit hash (`what` names the argument in a failure): its key. For the
-- other files too (`player:SetSkyHold`).
function api.WeatherKey(where, index, weather, what)
    if type(weather) == 'string' then
        if weather == '' then api.Fail('%s: argument %d (%s) must not be empty', where, index, what) end
        return P.hashOf(weather)
    end
    local key = api.Arg(where, index, weather, 'integer', what)
    if key < -2147483648 or key > LAST then
        api.Fail('%s: argument %d (%s) is a name or a 32-bit hash, not %d', where, index, what, key)
    end
    if key < 0 then key = key + 4294967296 end
    return key
end

Bucket:Method('SetWeather', function(self, weather, seconds)
    local where = 'bucket:SetWeather'
    seconds = api.Arg(where, 2, seconds, 'number?', 'seconds')
    if seconds ~= nil and not (seconds >= 0 and seconds <= MAX_WEATHER_CHANGE) then
        api.Fail('%s: argument 2 (seconds) is 0 to %d, not %g', where, MAX_WEATHER_CHANGE, seconds)
    end
    local key = api.WeatherKey(where, 1, weather, 'weather')
    server(where)
    return asked(where, P.bucketSetWeather(id(self), key, seconds))
end)

-- One step of a weather plan, `{ weather = name|hash, hours = number }`: its key and hours.
local function planStep(where, index, step)
    local what = ('steps[%d]'):format(index)
    if type(step) ~= 'table' then
        api.Fail('%s: argument 1 (%s) is a table { weather = ..., hours = ... }, not %s', where, what, type(step))
    end
    local key = api.WeatherKey(where, 1, step.weather, what .. '.weather')
    if key == 0 then api.Fail("%s: argument 1 (%s.weather) is a weather, not 0", where, what) end
    local hours = api.Arg(where, 1, step.hours, 'number', what .. '.hours')
    if not (hours > 0) then api.Fail('%s: argument 1 (%s.hours) is above 0, not %g', where, what, hours) end
    return key, hours
end

Bucket:Method('SetWeatherPlan', function(self, steps)
    local where = 'bucket:SetWeatherPlan'
    steps = api.Arg(where, 1, steps, 'table?', 'steps')
    if steps then api.WholeList(where, 'argument 1 (steps)', steps) end
    local keys, hours, total = {}, {}, 0
    for index, step in ipairs(steps or {}) do
        if index > MAX_PLAN_STEPS then
            api.Fail('%s: argument 1 (steps) has at most %d steps, not %d', where, MAX_PLAN_STEPS, #steps)
        end
        keys[index], hours[index] = planStep(where, index, step)
        total = total + hours[index]
    end
    if total > MAX_PLAN_HOURS then
        api.Fail('%s: argument 1 (steps) lasts at most %d game hours in all, not %g', where, MAX_PLAN_HOURS, total)
    end
    server(where)
    return asked(where, P.bucketSetWeatherPlan(id(self), keys, hours))
end)

Bucket:Method('GetWeatherForecast', function(self, hours)
    local where = 'bucket:GetWeatherForecast'
    hours = api.Arg(where, 1, hours, 'number?', 'hours')
    if hours ~= nil and not (hours >= 0) then
        api.Fail('%s: argument 1 (hours) is 0 or more, not %g', where, hours)
    end
    server(where)
    return P.bucketForecast(id(self), hours)
end)

Bucket:Method('GetTime', function(self)
    server('bucket:GetTime')
    return P.bucketTime(id(self))
end)

Bucket:Method('SetTime', function(self, hour, minute)
    local where = 'bucket:SetTime'
    hour = api.Arg(where, 1, hour, 'integer', 'hour')
    minute = api.Arg(where, 2, minute, 'integer', 'minute')
    if hour < 0 or hour > 23 then api.Fail('%s: argument 1 (hour) is 0 to 23, not %d', where, hour) end
    if minute < 0 or minute > 59 then api.Fail('%s: argument 2 (minute) is 0 to 59, not %d', where, minute) end
    server(where)
    return asked(where, P.bucketSetTime(id(self), hour, minute))
end)

Bucket:Method('IsTimeFrozen', function(self)
    server('bucket:IsTimeFrozen')
    return P.bucketFrozen(id(self))
end)

Bucket:Method('SetTimeFrozen', function(self, frozen)
    local where = 'bucket:SetTimeFrozen'
    api.Arg(where, 1, frozen, 'boolean', 'frozen')
    server(where)
    return asked(where, P.bucketFreeze(id(self), frozen))
end)

Bucket:Method('GetTimeSpeed', function(self)
    server('bucket:GetTimeSpeed')
    return P.bucketSpeed(id(self))
end)

Bucket:Method('SetTimeSpeed', function(self, speed)
    local where = 'bucket:SetTimeSpeed'
    api.Arg(where, 1, speed, 'number', 'speed')
    if speed == 0 then
        api.Fail('%s: argument 1 (speed) is above 0, not 0: use bucket:SetTimeFrozen to stop a clock', where)
    end
    if not (speed > 0 and speed <= MAX_TIME_SPEED) then
        api.Fail('%s: argument 1 (speed) is above 0 and at most %d, not %g', where, MAX_TIME_SPEED, speed)
    end
    server(where)
    return asked(where, P.bucketSetSpeed(id(self), speed))
end)

-- Game systems: the server gives P.bucketSetGameSystem(number, name, on), P.bucketGameSystem(number,
-- name) and P.bucketGameSystems(number). A name that is no place type and no game system is a
-- mistake in the script.
local function unknownSystem(where, name, closest)
    api.Fail("%s: argument 1 (name) '%s' is no game system or place type (did you mean '%s'?)",
        where, name, closest)
end

Bucket:Method('SetGameSystem', function(self, name, enabled)
    local where = 'bucket:SetGameSystem'
    api.Arg(where, 1, name, 'string', 'name')
    api.Arg(where, 2, enabled, 'boolean?', 'enabled')
    server(where)
    local ok, closest = P.bucketSetGameSystem(id(self), name, enabled)
    if not ok then unknownSystem(where, name, closest) end
    return true
end)

Bucket:Method('IsGameSystemEnabled', function(self, name)
    local where = 'bucket:IsGameSystemEnabled'
    api.Arg(where, 1, name, 'string', 'name')
    server(where)
    local on, closest = P.bucketGameSystem(id(self), name)
    if closest then unknownSystem(where, name, closest) end
    return on == true
end)

Bucket:Method('GetGameSystems', function(self)
    server('bucket:GetGameSystems')
    return P.bucketGameSystems(id(self))
end)

Bucket:Method('Close', function(self)
    notZero(self, 'bucket:Close')
    server('bucket:Close')
    return P.bucketClose(id(self))
end)

Bucket:Hook('OnClosed', {
    from = function(number)
        number = math.tointeger(number)
        if not number then return end
        return api.Bucket(number)
    end,
})

Bucket:ToString(function(self) return ('Bucket %d'):format(id(self)) end)

Bucket:Transfer(function(bucket) return id(bucket) end, function(number) return api.Bucket(number) end)
