local resource = GetCurrentResourceName()
local prefix = resource .. ':smoke:'
local current, ownedBlip, awaitingAck
local stopped = false
local testChecks = { 'json', 'export', 'scheduler', 'player', 'blip_create', 'blip_scale', 'blip_remove', 'map_visibility', 'runtime' }

local function report(check, status, detail)
    print(('[sdk smoke] client %s %s: %s'):format(status, check, detail))
end

local function validNonce(value)
    return type(value) == 'string' and #value > 0 and #value <= 128
        and value:match('^[%w_:%-]+$') ~= nil
end

local function finite(value)
    return type(value) == 'number' and value == value and math.abs(value) <= 20000
end

local function position()
    if type(PlayerPedId) ~= 'function' or type(GetEntityCoords) ~= 'function' then return nil end
    local ok, ped = pcall(PlayerPedId)
    if not ok or type(ped) ~= 'number' or ped <= 0 then return nil end
    local found, coords = pcall(GetEntityCoords, ped)
    if found and type(coords) == 'table' and finite(coords.x) and finite(coords.y) and finite(coords.z) then
        return coords
    end
end

local function nativeReady()
    return type(AddBlipForCoord) == 'function' and type(DoesBlipExist) == 'function'
        and type(SetBlipScale) == 'function' and type(RemoveBlip) == 'function'
end

local function cleanup()
    if not ownedBlip then return 'PASS' end
    if not nativeReady() then return 'WAIT' end
    local removed, accepted = pcall(RemoveBlip, ownedBlip)
    local checked, exists = pcall(DoesBlipExist, ownedBlip)
    if removed and accepted == true and checked and exists == false then
        ownedBlip = nil
        return 'PASS'
    end
    return 'FAIL'
end

exports('smokeEcho', function(token)
    if validNonce(token) then return 'sdk:' .. token end
end)

local function sendResults(run, results)
    if stopped or current ~= run then return end
    awaitingAck = run.nonce
    TriggerServerEvent(prefix .. 'result', run.nonce, results)
    SetTimeout(5000, function()
        if awaitingAck == run.nonce then
            awaitingAck = nil
            report('server_ack', 'WAIT', 'no acknowledgement within 5 seconds; use sdktest to retry')
        end
    end)
end

local function runTest(run, payload)
    local results = {}
    for _, check in ipairs(testChecks) do results[check] = 'WAIT' end
    local function record(check, status, detail)
        results[check] = status
        report(check, status, detail)
    end
    local ok = pcall(function()
        local cleared = cleanup()
        if cleared ~= 'PASS' then
            record('blip_remove', cleared, 'previous owned blip could not be removed; no new blip created')
            return
        end

        local decodedOk, decoded = pcall(json.decode, payload)
        local matched = decodedOk and type(decoded) == 'table' and decoded.nonce == run.nonce
            and decoded.version == 1 and type(decoded.player) == 'number' and decoded.player > 0
        local jsonOk = false
        if matched then
            local encodedOk, encoded = pcall(json.encode, { nonce = run.nonce, version = 1 })
            if encodedOk then
                local readOk, read = pcall(json.decode, encoded)
                jsonOk = readOk and type(read) == 'table' and read.nonce == run.nonce and read.version == 1
            end
        end
        record('json', jsonOk and 'PASS' or 'FAIL', 'decoded server challenge and checked local JSON round-trip')
        if not matched then return end

        local exported, echo = pcall(function() return exports[resource]:smokeEcho(run.nonce) end)
        record('export', exported and echo == 'sdk:' .. run.nonce and 'PASS' or 'FAIL', 'called this resource export through the registry')
        local timerFired = false
        SetTimeout(100, function() timerFired = true end)
        for _ = 1, 10 do
            Wait(100)
            if current ~= run or stopped then return end
            if timerFired then break end
        end
        record('scheduler', timerFired and 'PASS' or 'FAIL', 'CreateThread resumed after Wait and SetTimeout callback ran')

        local coords
        for attempt = 1, 20 do
            if current ~= run or stopped then return end
            coords = position()
            if coords and nativeReady() then break end
            if attempt < 20 then Wait(500) end
        end
        record('player', coords and 'PASS' or 'WAIT', 'local player and finite world coordinates')
        if not coords or not nativeReady() then
            record('blip_create', 'WAIT', 'player or named blip natives unavailable; update runtime or retry after world load')
            return
        end
        local created, handle = pcall(AddBlipForCoord, coords.x + 5.0, coords.y, coords.z)
        if not created or type(handle) ~= 'number' or handle <= 0 or handle % 1 ~= 0 then
            record('blip_create', 'WAIT', 'native bridge did not return a ready owned blip handle')
            return
        end
        ownedBlip = handle
        local checked, exists = pcall(DoesBlipExist, handle)
        record('blip_create', checked and exists == true and 'PASS' or 'FAIL', 'objective blip created five metres east of the observed player')
        if not checked or exists ~= true then
            record('blip_remove', cleanup(), 'cleanup after creation check failed')
            return
        end
        local scaled, accepted = pcall(SetBlipScale, handle, 1.2)
        record('blip_scale', scaled and accepted == true and 'PASS' or 'FAIL', 'native accepted scale 1.2 for the owned blip')
        record('blip_remove', cleanup(), 'removed probe handle and verified DoesBlipExist returned false')
        if ownedBlip then return end

        local visible, marker = pcall(AddBlipForCoord, coords.x + 5.0, coords.y, coords.z)
        if visible and type(marker) == 'number' and marker > 0 and marker % 1 == 0 then
            ownedBlip = marker
            local scaledOk, scaleAccepted = pcall(SetBlipScale, marker, 1.2)
            local existsOk, markerExists = pcall(DoesBlipExist, marker)
            if scaledOk and scaleAccepted == true and existsOk and markerExists == true then
                record('map_visibility', 'WAIT', 'open the map: objective marker five metres east; automatic cleanup after 30 seconds; custom labels unsupported')
            else
                record('map_visibility', 'FAIL', 'display marker lifecycle check failed')
                cleanup()
            end
            SetTimeout(30000, function()
                if current == run and ownedBlip == marker then
                    report('display_cleanup', cleanup(), '30-second display window ended')
                end
            end)
        else
            record('map_visibility', 'WAIT', 'display marker unavailable; no visual success claimed')
        end
        record('runtime', 'PASS', 'diagnostic completed without an uncaught Lua error')
    end)
    if not ok then
        record('runtime', 'FAIL', 'Lua diagnostic raised an error; attempted owned-blip cleanup')
        local removed = cleanup()
        if removed ~= 'PASS' then record('blip_remove', removed, 'error-path cleanup incomplete') end
    end
    sendResults(run, results)
end

RegisterNetEvent(prefix .. 'begin', function(nonce, payload)
    if not validNonce(nonce) or type(payload) ~= 'string' or #payload > 512 then return end
    if stopped then return end
    local run = { nonce = nonce }
    current, awaitingAck = run, nil
    CreateThread(function() runTest(run, payload) end)
end)

RegisterNetEvent(prefix .. 'clear', function(nonce)
    if not validNonce(nonce) or stopped then return end
    local run = { nonce = nonce }
    current, awaitingAck = run, nil
    local status = cleanup()
    report('blip_remove', status, 'sdkclear removed only this resource diagnostic marker')
    sendResults(run, { blip_remove = status })
end)

RegisterNetEvent(prefix .. 'ack', function(nonce)
    if validNonce(nonce) and awaitingAck == nonce then
        awaitingAck = nil
        report('server_ack', 'PASS', 'server accepted this player-bound nonce and diagnostic report')
    end
end)

RegisterNetEvent(prefix .. 'notice', function(status)
    if status == 'WAIT' then report('request', 'WAIT', 'test already active or rate limited; retry sdktest after 10 seconds') end
end)

AddEventHandler('onResourceStop', function(name)
    if name ~= resource then return end
    stopped, current, awaitingAck = true, nil, nil
    report('resource_stop_cleanup', cleanup(), 'removed owned diagnostic blip before resource stop')
end)

CreateThread(function()
    Wait(1000)
    for attempt = 1, 30 do
        if stopped then return end
        if position() then
            if current == nil then TriggerServerEvent(prefix .. 'request', 1) end
            return
        end
        if attempt < 30 then Wait(1000) end
    end
    report('auto_start', 'WAIT', 'world not ready after 30 attempts; run sdktest after spawning')
end)
