Population = {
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
