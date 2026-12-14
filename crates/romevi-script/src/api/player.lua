-- STAND-IN for Player (3.1) until stream 3a's class replaces this file and its reference. It
-- declares only what stream 3d needs to build on: Player.Get(id), player.Id and tostring, so
-- that `player:GetProfile` (profile.lua) has a class to extend. It does not set api.Player.
local api = ...

local Player = api.Class('Player', { var = 'player' })

Player:Function('Get', function(id)
    id = api.Arg('Player.Get', 1, id, 'integer', 'id')
    if id < 1 then return nil end
    return Player:Cached(id, function() return Player:New({ id = id }) end)
end)

Player:Property('Id', function(self) return api.Data(self).id end)

Player:ToString(function(self) return 'Player ' .. api.Data(self).id end)
