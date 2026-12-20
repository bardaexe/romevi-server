-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- wardrobe: players' skins by chat commands. A skin is a model and the pieces of its own
-- wardrobe (a head, a haircut, a shirt, a tattoo); the server keeps it for the player's account,
-- makes it again at their next join and shows it to everyone. Pieces are found in the docs'
-- catalog (a ped's wardrobe, clothing, hair, make-up and tattoos) by name or by hash.
description 'Skins by commands: a model, pieces on and off, tattoos, a try-on and back to plain'

scripts { 'server.lua' }
