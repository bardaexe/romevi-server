-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- compatible: a resource written as plain Lua, with the file names it always had.
--
-- `compatible_mode 'on'` makes Pluto's own keywords (class, new, switch and the others) plain
-- names in every script here. manifest.lua and .lua scripts are read like manifest.pluto and
-- .pluto ones.
description 'Plain Lua under Pluto: a script that uses "class" as a name'

compatible_mode 'on'
scripts { 'server.lua' }
