-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- player:TakePhoto: a photo of the player's game. Their launcher asked them before they joined, with
-- the reason this resource's manifest gives (`permissions`); their game takes the photo only while they
-- allow it (P.photo, classes/photo.rs). With a camera the photo is taken from that place, and the player
-- keeps seeing their own view. A promise of { width, height, png }, rejected with why not.
local api, P = ...

local Player = api.Extend('Player')
-- The narrowest and widest photo, and the width when none is given, in pixels
-- (romevi_session::photo).
local MIN_WIDTH, MAX_WIDTH, DEFAULT_WIDTH = 64, 1280, 640
-- The narrowest and widest field of view of a camera, in degrees, and the farthest a camera may be
-- from the player, in metres (romevi_session::photo).
local MIN_FIELD_OF_VIEW, MAX_FIELD_OF_VIEW = 5, 120
local MAX_CAMERA_DISTANCE = 200
-- What a camera's table may name.
local CAMERA_KEYS = { 'from', 'lookAt', 'fieldOfView' }

-- A finite Vector3 (or Vector4, whose w is left out) at `camera.<key>`.
local function point(where, camera, key)
    local value = camera[key]
    if api.Is(value, 'Vector4') then value = value:ToVector3() end
    if not api.Is(value, 'Vector3') then
        api.Fail('%s: camera.%s must be a Vector3', where, key)
    end
    for _, n in ipairs({ value.x, value.y, value.z }) do
        if n ~= n or n == math.huge or n == -math.huge then
            api.Fail('%s: camera.%s must be a finite position', where, key)
        end
    end
    return value
end

-- The camera a script names, checked, as P.photo takes it; nil for none.
local function cameraOf(where, camera)
    camera = api.Arg(where, 2, camera, 'table?', 'camera')
    if camera == nil then return nil end
    for key in pairs(camera) do
        local known = false
        for _, allowed in ipairs(CAMERA_KEYS) do known = known or key == allowed end
        if not known then api.Unknown('player:TakePhoto camera', key, CAMERA_KEYS) end
    end
    local from, lookAt = point(where, camera, 'from'), point(where, camera, 'lookAt')
    if from.x == lookAt.x and from.y == lookAt.y and from.z == lookAt.z then
        api.Fail('%s: camera.lookAt must not be camera.from', where)
    end
    local fieldOfView = camera.fieldOfView
    if fieldOfView ~= nil and (type(fieldOfView) ~= 'number' or fieldOfView ~= fieldOfView
            or fieldOfView < MIN_FIELD_OF_VIEW or fieldOfView > MAX_FIELD_OF_VIEW) then
        api.Fail('%s: camera.fieldOfView is %d to %d degrees', where, MIN_FIELD_OF_VIEW, MAX_FIELD_OF_VIEW)
    end
    return {
        from = { from.x, from.y, from.z },
        lookAt = { lookAt.x, lookAt.y, lookAt.z },
        fieldOfView = fieldOfView,
    }
end

-- Why `player` cannot have a photo taken from `camera` now, or nil.
local function refusal(player, camera)
    if not player:IsSpawned() then return 'the player is not spawned' end
    if player:IsSpectating() then return 'the player is spectating' end
    local at = player:GetPosition()
    if not at then return 'the player is not spawned' end
    local dx, dy, dz = camera.from[1] - at.x, camera.from[2] - at.y, camera.from[3] - at.z
    if dx * dx + dy * dy + dz * dz > MAX_CAMERA_DISTANCE * MAX_CAMERA_DISTANCE then
        return ('the camera is farther than %d metres from the player'):format(MAX_CAMERA_DISTANCE)
    end
end

Player:Method('TakePhoto', function(self, width, camera)
    local where = 'player:TakePhoto'
    api.Permitted(where, 'screenshots')
    width = api.Arg(where, 1, width, 'integer?', 'width')
    if width and (width < MIN_WIDTH or width > MAX_WIDTH) then
        api.Fail('%s: argument 1 (width) is %d to %d pixels, not %d', where, MIN_WIDTH, MAX_WIDTH, width)
    end
    camera = cameraOf(where, camera)
    local promise = api.NewPromise()
    local refused = camera and refusal(self, camera)
    if refused then
        api.Reject(promise, refused)
        return promise
    end
    local cannot = P.photo(self.Id, width or DEFAULT_WIDTH, camera, function(taken, photoWidth, height, png)
        if taken then
            api.Resolve(promise, { width = photoWidth, height = height, png = png })
        else
            api.Reject(promise, tostring(photoWidth))
        end
    end)
    if cannot then api.Reject(promise, cannot) end
    return promise
end)
