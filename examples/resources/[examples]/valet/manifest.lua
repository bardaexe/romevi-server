-- valet: shared vehicles kept, locked and ghosted by a resource.
--
-- The server decides who sits where and which game simulates each vehicle; this resource only
-- says no when it wants to (CancelEvent), changes vehicles through the server's entity
-- functions, and keeps parked cars across restarts in its own storage (KVP).
fx_version 'cerulean'
game 'gta6'

description 'Park, lock and ghost shared vehicles; parked cars come back after a restart'

server_script 'server.lua'
