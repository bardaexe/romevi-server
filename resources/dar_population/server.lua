local DAR = exports.dar_core:getSharedObject()
local groups = {
    pedestrians = {config=Population.Pedestrians, kind='pedestrian', task='wander'},
    traffic = {config=Population.Traffic, kind='vehicle', task='drive'},
    parked = {config=Population.ParkedCars, kind='vehicle', task='parked'},
}
local order = {'pedestrians', 'traffic', 'parked'}
local function catalog(counts)
    local entries = {}
    for _, name in ipairs(order) do
        local group = groups[name]
        local config = group.config
        local count = counts[name]
        assert(DAR.Integer(count, 512), 'invalid '..name..' count')
        assert(count <= #config.slots, name..' count exceeds measured spawn slots')
        assert(count == 0 or #config.models > 0, name..' models missing')
        assert(name ~= 'traffic' or count == 0 or #config.driverModels > 0, 'driver models missing')
        for i = 1, count do
            local slot = config.slots[i]
            entries[#entries+1] = {
                key=name..'_'..i, kind=group.kind, task=group.task,
                model=config.models[(i-1)%#config.models+1],
                driver_model=name=='traffic' and config.driverModels[(i-1)%#config.driverModels+1] or nil,
                pose={position=slot.position, heading=slot.heading or 0.0, velocity={0.0,0.0,0.0}},
            }
        end
    end
    return entries
end
local function currentCounts()
    local counts = {}
    for _, name in ipairs(order) do counts[name] = groups[name].config.count end
    return counts
end
local activePreset = Population.Preset
local activeDensity = Population.Density or 1.0
local active = Population.Enabled ~= false
local function presetCounts(name, density)
    local preset = Population.Presets and Population.Presets[name]
    assert(type(preset) == 'table', 'unknown population preset')
    assert(type(density) == 'number' and density == density and density >= 0 and density <= 2,
        'density must be between 0.0 and 2.0')
    local counts = {}
    for _, group in ipairs(order) do
        assert(DAR.Integer(preset[group], 512), 'invalid preset '..group..' count')
        counts[group] = math.min(math.floor(preset[group] * density), #groups[group].config.slots)
    end
    return counts
end
local function apply(counts)
    -- Validate/build and commit before publishing any changed settings. A failed
    -- Lua/SQLite transaction leaves both the catalog and command state intact.
    local total = SetWorldPopulation(catalog(counts))
    for _, name in ipairs(order) do groups[name].config.count = counts[name] end
    print(('Shared population: %d pedestrians, %d moving cars, %d parked cars (%d entities)'):format(
        counts.pedestrians, counts.traffic, counts.parked, total))
end
local function applyPreset(name, density)
    local counts = presetCounts(name, density)
    apply(counts)
    activePreset, activeDensity = name, density
    active = name ~= 'off'
    local desired = Population.Presets[name]
    print(('Population preset %s, density %.2f; targets %d/%d/%d, measured slots %d/%d/%d'):format(
        name, density, math.floor(desired.pedestrians * density),
        math.floor(desired.traffic * density), math.floor(desired.parked * density),
        #Population.Pedestrians.slots, #Population.Traffic.slots, #Population.ParkedCars.slots))
end
if GetGameMode() == 'free-roam' then
    if Population.Enabled == false then
        apply({pedestrians = 0, traffic = 0, parked = 0})
        print('Shared population disabled; configure measured slots and verify native clients before enabling.')
    elseif activePreset then
        applyPreset(activePreset, activeDensity)
    else
        -- Existing custom configurations with explicit counts remain supported.
        apply(currentCounts())
    end
    RegisterCommand('population', function(id, args)
        if not DAR.IsAdmin(id) then return end
        if #args == 1 and args[1] == 'status' then
            local counts = currentCounts()
            local label = activePreset or 'custom'
            if not active then label = 'disabled ('..label..')' end
            print(('Population %s, density %.2f: %d pedestrians, %d moving cars, %d parked cars'):format(
                label, activeDensity, counts.pedestrians, counts.traffic, counts.parked))
            return
        end
        local ok, err
        if #args == 2 and args[1] == 'preset' then
            ok, err = pcall(applyPreset, args[2], activeDensity)
        elseif #args == 2 and args[1] == 'density' and activePreset then
            ok, err = pcall(applyPreset, activePreset, tonumber(args[2]))
        elseif #args == 2 and groups[args[1]] and DAR.Integer(tonumber(args[2]), 512) then
            local counts = currentCounts()
            counts[args[1]] = tonumber(args[2])
            ok, err = pcall(apply, counts)
            if ok then activePreset = nil; active = true end
        else
            print('Usage: population status | preset off|low|normal|high | density 0.0-2.0 | pedestrians|traffic|parked <count>')
            return
        end
        if not ok then print('Population unchanged: '..tostring(err)) end
    end, true)
end
