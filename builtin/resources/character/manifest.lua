-- SPDX-License-Identifier: LGPL-3.0-or-later
-- From XEL's xel_character, resource.toml (github.com/xel-framework/xel, commit 2d36c50f), by
-- Xeltax; adapted for ROME VI, December 2026.
--
-- The character screen: a new player chooses a face, a body and clothes before their first
-- spawn. Built into the server; `export-resource character` writes this copy out to change it.
description "The character screen: a face, a body and clothes of one's own"
author 'Xeltax (XEL), adapted by ROME VI'
version '1.0.0'

-- config.lua and every_style/styles.lua before pieces.lua, which reads both.
scripts { 'looks.lua', 'every_style/styles.lua', 'config.lua', 'pieces.lua', 'sheets.lua', 'server.lua' }

ui_page 'ui/index.html'
files { 'ui/**/*' }
