if GetGameMode() ~= 'free-roam' or not RespawnConfig.Enabled then return end

assert(type(IsPlayerDead) == 'function', 'dar_respawn requires the matching server death-state API')
local delay = RespawnConfig.DelayMilliseconds
local interval = RespawnConfig.CheckMilliseconds
assert(math.type(delay) == 'integer' and delay >= 1000 and delay <= 300000, 'invalid respawn delay')
assert(math.type(interval) == 'integer' and interval >= 100 and interval <= 5000, 'invalid death check interval')

local core = exports.dar_core:getSharedObject()
local pending = {}

AddEventHandler('playerDropped', function()
    pending[source] = nil
end)

CreateThread(function()
    while true do
        for _, id in ipairs(core.GetActivePlayers()) do
            local player = core.GetPlayerFromId(id)
            local identifier = player.getIdentifier()
            local ticket = pending[id]
            if IsPlayerDead(id) ~= true then
                pending[id] = nil
            elseif not ticket or ticket.identifier ~= identifier then
                pending[id] = { identifier = identifier, due = GetGameTimer() + delay }
            elseif GetGameTimer() >= ticket.due then
                pending[id] = nil
                -- No client event accepts a player ID or arbitrary spawn.
                if not core.RespawnPlayer(id, RespawnConfig.Spawn) then
                    print('Respawn refused: check the server spawn and character state')
                end
            end
        end
        -- One coroutine and at most one record per connected player. Death
        -- toggles cannot accumulate delayed callbacks in the Lua scheduler.
        for id in pairs(pending) do
            local player = core.GetPlayerFromId(id)
            if not player or not player.isReady() then pending[id] = nil end
        end
        Wait(interval)
    end
end)
