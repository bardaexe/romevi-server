-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- player:TakePhoto: a photo of the player's game. Their launcher asked them before they joined, with
-- the reason this resource's manifest gives (`permissions`); their game takes the photo only while they
-- allow it (P.photo, classes/photo.rs). A promise of { width, height, png }, rejected with why not.
local api, P = ...

local Player = api.Extend('Player')
-- The narrowest and widest photo, and the width when none is given, in pixels
-- (romevi_session::photo).
local MIN_WIDTH, MAX_WIDTH, DEFAULT_WIDTH = 64, 1280, 640

Player:Method('TakePhoto', function(self, width)
    local where = 'player:TakePhoto'
    api.Permitted(where, 'screenshots')
    width = api.Arg(where, 1, width, 'integer?', 'width')
    if width and (width < MIN_WIDTH or width > MAX_WIDTH) then
        api.Fail('%s: argument 1 (width) is %d to %d pixels, not %d', where, MIN_WIDTH, MAX_WIDTH, width)
    end
    local promise = api.NewPromise()
    local cannot = P.photo(self.Id, width or DEFAULT_WIDTH, function(taken, photoWidth, height, png)
        if taken then
            api.Resolve(promise, { width = photoWidth, height = height, png = png })
        else
            api.Reject(promise, tostring(photoWidth))
        end
    end)
    if cannot then api.Reject(promise, cannot) end
    return promise
end)
