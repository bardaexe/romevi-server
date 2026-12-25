-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- player:TakePhoto: a photo of the player's game. The player's own game decides whether it may
-- be taken: it asks them, once, and keeps their answer on their PC (P.photo, classes/photo.rs).
-- A promise of { width, height, png }, rejected with why not.
local api, P = ...

local Player = api.Extend('Player')
-- The narrowest and widest photo, and the width when none is given, in pixels
-- (romevi_session::photo); the longest reason, in characters (romevi_session::capture).
local MIN_WIDTH, MAX_WIDTH, DEFAULT_WIDTH = 64, 1280, 640
local MAX_REASON = 120

Player:Method('TakePhoto', function(self, width, reason)
    local where = 'player:TakePhoto'
    width = api.Arg(where, 1, width, 'integer?', 'width')
    reason = api.Arg(where, 2, reason, 'string?', 'reason')
    if width and (width < MIN_WIDTH or width > MAX_WIDTH) then
        api.Fail('%s: argument 1 (width) is %d to %d pixels, not %d', where, MIN_WIDTH, MAX_WIDTH, width)
    end
    if reason and (utf8.len(reason) or #reason) > MAX_REASON then
        api.Fail('%s: argument 2 (reason) is at most %d characters', where, MAX_REASON)
    end
    local promise = api.NewPromise()
    local cannot = P.photo(self.Id, width or DEFAULT_WIDTH, reason or '', function(taken, photoWidth, height, png)
        if taken then
            api.Resolve(promise, { width = photoWidth, height = height, png = png })
        else
            api.Reject(promise, tostring(photoWidth))
        end
    end)
    if cannot then api.Reject(promise, cannot) end
    return promise
end)
