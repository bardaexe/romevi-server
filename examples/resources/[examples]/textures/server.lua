-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The game's texture replaced, and the two this resource streams (stream/<name>.dds).
local ORIGINAL = 'overpassmedium'
local SEASONS = { 'ad_summer', 'ad_winter' }

local season = 1

-- Show the season's texture in every player's game, a game that joins later too.
local function show()
    if Textures.Replace(ORIGINAL, SEASONS[season]) then
        print(('textures: %s shows %s (key 0x%016X)'):format(
            ORIGINAL, SEASONS[season], Hash.Texture(ORIGINAL)))
    end
end

show()

-- /season: the other texture.
Command.Register('season', function()
    season = season % #SEASONS + 1
    show()
end)

-- /noseason: the game's own texture again.
Command.Register('noseason', function()
    print(('textures: restored %s: %s'):format(ORIGINAL, tostring(Textures.Restore(ORIGINAL))))
end)

-- /replacements: what every resource replaced.
Command.Register('replacements', function()
    for _, entry in ipairs(Textures.GetReplacements()) do
        print(('textures: 0x%016X -> %s (%s)'):format(entry.original, entry.texture, entry.resource))
    end
end)
