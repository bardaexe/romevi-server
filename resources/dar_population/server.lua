local DAR = exports.dar_core:getSharedObject()
local groups = {
    pedestrians = {config=Population.Pedestrians, kind='pedestrian', task='wander'},
    traffic = {config=Population.Traffic, kind='vehicle', task='drive'},
    parked = {config=Population.ParkedCars, kind='vehicle', task='parked'},
}
local order = {'pedestrians', 'traffic', 'parked'}
local function catalog()
    local entries = {}
    for _, name in ipairs(order) do
        local group = groups[name]
        local config = group.config
        assert(DAR.Integer(config.count, 512), 'invalid '..name..' count')
        assert(config.count <= #config.slots, name..' count exceeds measured spawn slots')
        assert(config.count == 0 or #config.models > 0, name..' models missing')
        assert(name ~= 'traffic' or config.count == 0 or #config.driverModels > 0, 'driver models missing')
        for i = 1, config.count do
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
local function apply()
    local total = SetWorldPopulation(catalog())
    print(('Shared population: %d pedestrians, %d moving cars, %d parked cars (%d entities)'):format(
        Population.Pedestrians.count, Population.Traffic.count, Population.ParkedCars.count, total))
end
if GetGameMode() == 'free-roam' then
    apply()
    RegisterCommand('population', function(id, args)
        if not DAR.IsAdmin(id) then return end
        local group = groups[args[1]]
        local count = tonumber(args[2])
        if #args ~= 2 or not group or not DAR.Integer(count, 512) then
            print('Usage: population pedestrians|traffic|parked <count>')
            return
        end
        local previous = group.config.count
        group.config.count = count
        local ok, err = pcall(apply)
        if not ok then group.config.count = previous; print('Population unchanged: '..tostring(err)) end
    end, true)
end
