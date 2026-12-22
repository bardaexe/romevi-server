-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- player:TakePhoto: a photo of the player's game, only while they share `screenshots` with this
-- server. Their decision is asked first, every time, the way player:GetProfile asks it
-- (P.profile, classes/profile.rs); once it is shared, their game is asked for the photo
-- (P.photo, classes/photo.rs). A promise of { width, height, png }, rejected with why not.
local api, P = ...

local Player = api.Extend('Player')
-- The narrowest and widest photo, and the width when none is given, in pixels
-- (romevi_session::photo).
local MIN_WIDTH, MAX_WIDTH, DEFAULT_WIDTH = 64, 1280, 640
local REFUSED = 'the player does not share screenshots with this server'

Player:Method('TakePhoto', function(self, width)
    local where = 'player:TakePhoto'
    width = api.Arg(where, 1, width, 'integer?', 'width')
    if width and (width < MIN_WIDTH or width > MAX_WIDTH) then
        api.Fail('%s: argument 1 (width) is %d to %d pixels, not %d', where, MIN_WIDTH, MAX_WIDTH, width)
    end
    local promise = api.NewPromise()
    local player = self.Id
    local why = P.profile(player, { 'screenshots' }, function(reached, shared)
        if not reached then return api.Reject(promise, tostring(shared)) end
        if shared.screenshots == nil then return api.Reject(promise, REFUSED) end
        local cannot = P.photo(player, width or DEFAULT_WIDTH, function(taken, photoWidth, height, png)
            if taken then
                api.Resolve(promise, { width = photoWidth, height = height, png = png })
            else
                api.Reject(promise, tostring(photoWidth))
            end
        end)
        if cannot then api.Reject(promise, cannot) end
    end)
    if why then api.Fail('%s: %s', where, why) end
    return promise
end)
