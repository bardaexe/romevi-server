-- arena: a team deathmatch on the server's fight rules.
--
-- The server is the referee: it judges every hit, takes the damage from its weapon table and
-- orders the games to show it. This resource only sets the rules (teams, friendly fire, a safe
-- spawn, one weapon made stronger), listens to what happens, and brings the dead back.
fx_version 'cerulean'
game 'gta6'

description 'Two teams, a safe spawn, respawns and a score'

server_script 'server.lua'
