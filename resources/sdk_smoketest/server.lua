local resource = GetCurrentResourceName()
local prefix = resource .. ':smoke:'
local active, cooldown = {}, {}
local sequence = 0
local session = ('%d-%d'):format(os.time(), math.random(0, 2147483647))
local checks = { 'json', 'export', 'scheduler', 'player', 'blip_create', 'blip_scale', 'blip_remove', 'map_visibility', 'runtime' }
local statuses = { PASS = true, FAIL = true, WAIT = true }
local observations = {
    json = 'client-reported challenge decode and JSON round-trip',
    export = 'client-reported resource registry call',
    scheduler = 'client-reported CreateThread/Wait/SetTimeout execution',
    player = 'client-reported local player and finite coordinates',
    blip_create = 'client-reported owned handle and DoesBlipExist',
    blip_scale = 'client-reported native scale acceptance',
    blip_remove = 'client-reported removal and DoesBlipExist false',
    map_visibility = 'manual confirmation required; map marker lasts at most 30 seconds',
    runtime = 'client-reported Lua diagnostic completion',
}

local function report(player, check, status, detail)
    print(('[sdk smoke] player=%d %s %s: %s'):format(player, status, check, detail))
end

local function playerExists(player)
    return type(player) == 'number' and player > 0 and player % 1 == 0 and GetPlayerName(player) ~= nil
end

local function limited(player, action, delay)
    local bucket = cooldown[player]
    if not bucket then bucket = {}; cooldown[player] = bucket end
    if bucket[action] then return true end
    local token = {}
    bucket[action] = token
    SetTimeout(delay, function()
        if cooldown[player] == bucket and bucket[action] == token then
            bucket[action] = nil
            if next(bucket) == nil then cooldown[player] = nil end
        end
    end)
    return false
end

exports('smokeEcho', function(token)
    if type(token) == 'string' and #token <= 128 then return 'sdk:' .. token end
end)

local function serverProbes(player, run)
    local jsonOk = pcall(function()
        local decoded = json.decode(json.encode({ nonce = run.nonce, version = 1 }))
        assert(type(decoded) == 'table' and decoded.nonce == run.nonce and decoded.version == 1)
    end)
    report(player, 'server_json', jsonOk and 'PASS' or 'FAIL', 'JSON round-trip checked actual decoded values')
    local exportOk, echo = pcall(function() return exports[resource]:smokeEcho(run.nonce) end)
    report(player, 'server_export', exportOk and echo == 'sdk:' .. run.nonce and 'PASS' or 'FAIL', 'called local export through resource registry')
    if type(SetResourceKvp) ~= 'function' or type(GetResourceKvp) ~= 'function' then
        report(player, 'server_kvp', 'WAIT', 'resource KVP API unavailable in this server build')
    else
        local kvpOk = pcall(function()
            local key = 'sdk_smoke_probe'
            local previous = GetResourceKvp(key)
            if previous ~= nil and type(previous) ~= 'string' then error('unexpected KVP type') end
            local wrote, actual = pcall(function()
                SetResourceKvp(key, run.nonce)
                return GetResourceKvp(key)
            end)
            -- A fixed resource-scoped key prevents unbounded diagnostic storage.
            -- No delete API exists; a previously absent key is reset to empty.
            SetResourceKvp(key, previous or '')
            assert(wrote and actual == run.nonce and GetResourceKvp(key) == (previous or ''))
        end)
        report(player, 'server_kvp', kvpOk and 'PASS' or 'FAIL', 'wrote/read/restored one resource-scoped diagnostic key')
    end
    local fired = false
    SetTimeout(100, function() fired = true end)
    CreateThread(function()
        Wait(250)
        if run.cancelled or not playerExists(player) then return end
        report(player, 'server_scheduler', fired and 'PASS' or 'FAIL', 'CreateThread/Wait resumed and SetTimeout fired')
    end)
end

local function begin(player, mode)
    if not playerExists(player) then
        report(0, 'target', 'FAIL', 'expected a connected positive player ID')
        return
    end
    if limited(player, mode, mode == 'test' and 10000 or 2000) or (mode == 'test' and active[player]) then
        if not limited(player, 'notice', 2000) then
            report(player, 'request', 'WAIT', 'already active or rate limited; test interval 10 seconds, clear interval 2 seconds')
            TriggerClientEvent(prefix .. 'notice', player, 'WAIT')
        end
        return
    end
    sequence = sequence + 1
    local run = { nonce = resource .. ':' .. session .. ':' .. player .. ':' .. sequence, mode = mode }
    if active[player] then active[player].cancelled = true end
    active[player] = run
    SetTimeout(20000, function()
        if active[player] ~= run then return end
        active[player] = nil
        report(player, 'nonce_roundtrip', 'WAIT', 'no valid client report within 20 seconds; sdktest can retry')
    end)
    if mode == 'clear' then
        TriggerClientEvent(prefix .. 'clear', player, run.nonce)
        return
    end
    serverProbes(player, run)
    local encoded, payload = pcall(json.encode, { version = 1, nonce = run.nonce, player = player })
    if not encoded then
        active[player] = nil
        report(player, 'challenge', 'FAIL', 'could not encode server challenge')
        return
    end
    TriggerClientEvent(prefix .. 'begin', player, run.nonce, payload)
    report(player, 'nonce_roundtrip', 'WAIT', 'challenge sent; awaiting source-bound reply')
end

RegisterNetEvent(prefix .. 'request', function(version)
    local player = source
    if not playerExists(player) or version ~= 1 then return end
    begin(player, 'test')
end)

RegisterNetEvent(prefix .. 'result', function(nonce, results)
    local player = source
    if not playerExists(player) then return end
    local run = active[player]
    if not run or type(nonce) ~= 'string' or #nonce > 128 or nonce ~= run.nonce or type(results) ~= 'table' then return end
    local expected = run.mode == 'clear' and { 'blip_remove' } or checks
    local expectedKeys = {}
    for _, check in ipairs(expected) do
        expectedKeys[check] = true
        if type(results[check]) ~= 'string' or not statuses[results[check]] then return end
    end
    for key in pairs(results) do
        if not expectedKeys[key] then return end
    end
    -- Visual rendering is deliberately never accepted as an automated PASS.
    if run.mode == 'test' and results.map_visibility == 'PASS' then return end
    active[player] = nil
    report(player, 'nonce_roundtrip', 'PASS', 'received a validated report from the challenged host sender')
    for _, check in ipairs(expected) do
        report(player, 'client_' .. check, results[check], observations[check])
    end
    TriggerClientEvent(prefix .. 'ack', player, nonce)
end)

local function commandTarget(sender, args)
    if type(sender) ~= 'number' or sender < 0 or sender % 1 ~= 0 or type(args) ~= 'table' then return nil end
    if sender > 0 then
        if next(args) ~= nil then
            report(sender, 'command', 'FAIL', 'in-game commands take no player argument and operate on self')
            return nil
        end
        return sender
    end
    if #args ~= 1 or type(args[1]) ~= 'string' or #args[1] > 16 or not args[1]:match('^[1-9]%d*$') then
        report(0, 'command', 'FAIL', 'server console usage: sdktest <player id> or sdkclear <player id>')
        return nil
    end
    return tonumber(args[1])
end

RegisterCommand('sdktest', function(sender, args)
    if type(sender) ~= 'number' or sender < 0 or sender % 1 ~= 0 or limited(sender, 'command_test', 1000) then return end
    local player = commandTarget(sender, args)
    if player then begin(player, 'test') end
end, false)

RegisterCommand('sdkclear', function(sender, args)
    if type(sender) ~= 'number' or sender < 0 or sender % 1 ~= 0 or limited(sender, 'command_clear', 1000) then return end
    local player = commandTarget(sender, args)
    if player then begin(player, 'clear') end
end, false)

AddEventHandler('playerDropped', function()
    local player = source
    if type(player) == 'number' then
        if active[player] then active[player].cancelled = true end
        active[player], cooldown[player] = nil, nil
    end
end)

print('[sdk smoke] ready: automatic client attempt after world readiness; console: sdktest <player id>; in game: sdktest; sdkclear removes the owned marker')
