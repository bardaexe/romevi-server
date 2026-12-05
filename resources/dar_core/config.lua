Config = {
    StartingCash = 500,
    StartingBank = 2500,
    MaxBalance = 1000000000,
    MaxWeight = 30000,
    PaycheckMilliseconds = 300000,
    SellMultiplier = 0.6,
    Admins = {}, -- Verified leonida:<account id> identifiers; never sent to clients.
    -- Set a measured server spawn before enabling native Roleplay entry.
    -- RoleplaySpawn = {position={x,y,z}, heading=radians},
    RoleplaySpawn = nil,
    Items = {
        water = { label = 'Water', weight = 500 },
        bread = { label = 'Bread', weight = 250 }
    },
    Jobs = {
        unemployed = { label = 'Unemployed', grades = { ['0'] = { label = 'Citizen', salary = 25 } } },
        police = { label = 'Police', grades = { ['0'] = { label = 'Recruit', salary = 120 } } },
        bar = { label = 'Bar', grades = { ['0'] = { label = 'Bartender', salary = 80 } } },
        business = { label = 'Business', grades = { ['0'] = { label = 'Employee', salary = 90 } } }
    },
    -- Add measured entrance/interior coordinates before enabling a property.
    -- homes = { id = { price=1000, entrance={x=0,y=0,z=10}, interior={x=10,y=0,z=10} } }
    Properties = {}
}
