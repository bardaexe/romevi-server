-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- chat: a chat built from a page, a key and the commands' replies.
--
-- T opens the line, Enter sends it, Escape leaves. A line that starts with `/` runs a command
-- as the player; anything else goes to everyone. Other resources write in it with the exports
-- `Send(target, author, text)` and `Clear(target)`.
description 'A chat in a page: lines, commands and their replies'

scripts { 'server.lua' }

ui_page 'html/index.html'
files {
    'html/index.html',
    'html/chat.css',
    'html/chat.js',
}
