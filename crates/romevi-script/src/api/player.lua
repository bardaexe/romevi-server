-- Player (3.1): a stand-in until the Player class of its own stream arrives, with only what the
-- natives and in-game functions need: Player.Get(id) and player.Id. One object per player while
-- they are in the server (1.6).
local api, P = ...

local Player = api.Class('Player', { var = 'player' })

local function get(id)
    if math.type(id) ~= 'integer' or id <= 0 or not P.fnJoined(id) then return nil end
    return Player:Cached(id, function() return Player:New({ id = id }) end)
end

api.Player = get

Player:Function('Get', function(id)
    return get(api.Arg('Player.Get', 1, id, 'integer', 'id'))
end)

Player:Property('Id', function(self) return api.Data(self).id end)

Player:ToString(function(self) return 'Player ' .. api.Data(self).id end)
