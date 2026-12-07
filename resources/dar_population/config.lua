Population = {
    Enabled = false, -- Enable after measuring spawn slots and testing native clients.
    Preset = 'normal',
    Density = 1.0, -- 0.0 through 2.0; does not bypass available slots or entity limits.
    Presets = {
        off = {pedestrians = 0, traffic = 0, parked = 0},
        low = {pedestrians = 6, traffic = 4, parked = 2},
        normal = {pedestrians = 12, traffic = 8, parked = 4},
        high = {pedestrians = 24, traffic = 16, parked = 8},
    },
    -- Counts are server-wide, not multiplied by connected players.
    -- Add measured sidewalk/road/parking slots before increasing the limits.
    -- No random coordinates: roads can be stacked above another road.
    Pedestrians = {count = 0, models = {'10960347306310371564'}, slots = {}},
    Traffic = {count = 0, models = {'1721641515765811298'}, driverModels = {'10960347306310371564'}, slots = {}},
    ParkedCars = {count = 0, models = {'9348849574835162371'}, slots = {}},
    -- A slot: {position={x,y,z}, heading=0.0}; heading is radians.
    -- These are measured spawn slots, not navigation destinations. The native
    -- owner runs wandering/driving AI and reports movement to the server.
}
