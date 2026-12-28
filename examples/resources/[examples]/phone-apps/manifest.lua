-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- phone-apps: two apps of a resource on the game's own phone. Notes is a page of the resource on
-- the phone's screen; Jobs is a list in the look of the phone's own apps, without a page.
description 'Two apps for the phone: notes on a page of their own, and a list of jobs'

scripts { 'server.lua' }

-- The page of the Notes app: a phone shows only pages that are listed here.
dui_page 'ui/notes.html'
files {
    'pictures/notes.png',
    'ui/notes.html',
    'ui/notes.css',
    'ui/notes.js',
}
