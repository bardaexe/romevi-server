-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- garage-props: a resource that streams its own props and places them once a player's game has
-- them.
--
-- Put your files in stream/: a model (garage_shelf.zdr), its archetypes (garage_shelf.ztyp)
-- and its textures (garage_shelf.ztd), each a file the game's own tools wrote. The server
-- checks and lists them when the resource starts; every player's game downloads them before it
-- needs them. maps/garage.lua places two shelves where they always stand; server.lua places a
-- third once a player's game has the model. With stream/ empty the shelves are there, but games
-- without the model do not show them.
description 'Stream custom props and place them when each player is ready'

scripts { 'server.lua' }
maps { 'maps/garage.lua' }
