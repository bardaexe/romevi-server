-- compound: a guarded compound every player shares, with a locked door and pickups.
--
-- The server keeps the guards, the door and the pickups; a nearby player's game simulates each
-- guard and runs its patrol. Players hurt guards through the server's referee, the door opens
-- for everyone when the last guard falls, and each pickup goes to the first player who reaches it.
fx_version 'cerulean'
game 'gta6'

description 'A guarded compound: shared guards on patrol, a door locked until they fall, pickups'

server_script 'server.lua'
