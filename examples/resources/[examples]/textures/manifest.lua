-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- textures: a resource that streams two textures of its own and shows one in place of a texture
-- of the game.
--
-- stream/ad_summer.dds and stream/ad_winter.dds are ordinary DDS files (any image tool writes
-- them: 128 x 128 RGBA8 without mip levels, 64 x 64 RGBA8 with them). The server checks them
-- when the resource starts; every player's game downloads them and builds its own texture store
-- from them. server.lua makes the game's `overpassmedium` texture show one of them, and
-- /season switches between the two.
description 'Stream two textures and show them in place of one of the game'

scripts { 'server.lua' }
