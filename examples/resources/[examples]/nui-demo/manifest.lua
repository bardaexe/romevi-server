-- nui-demo: a page (NUI) the server drives.
--
-- ROME VI resources have no client scripts: the server tells each player's game what to show.
-- The page below is sent to every player and drawn over their game; server.lua talks to it.
fx_version 'cerulean'
game 'gta6'

description 'A page over the game, driven from the server'

server_script 'server.lua'

ui_page 'ui/index.html'
files {
    'ui/index.html',
    'ui/style.css',
    'ui/app.js',
}
