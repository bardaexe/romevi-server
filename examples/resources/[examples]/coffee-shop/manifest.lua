-- coffee-shop: a counter with the game's own prompt that opens a menu of the game's own.
--
-- The server decides everything: the game only reports that a player used the counter or chose a
-- row, and the server checks it before these hooks run. Money is kept in this resource's own
-- storage, by account.
description 'A coffee counter: the game prompt opens a menu; buying takes money kept in storage'

scripts { 'server.lua' }
