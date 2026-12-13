-- arena: a team deathmatch on the server's fight rules.
--
-- The server is the referee: it judges every hit, takes the damage from its weapon table and
-- orders the games to show it. Explosions, rockets, grenades and fire too: the server decides
-- each one and computes its damage from distance. This resource only sets the rules (teams,
-- friendly fire, a safe spawn where nothing explodes or burns, one weapon made stronger,
-- grenades made weaker, no tear gas), listens to what happens, calls in an air strike now and
-- then, and brings the dead back.
fx_version 'cerulean'
game 'gta6'

description 'Two teams, a safe spawn, explosions and air strikes, respawns and a score'

server_script 'server.lua'
