-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- What players say in the chat or the console:
--   /givecar <model>   a new car (admins)
--   /cars              the player's cars and their numbers
--   /callcar [number]  brings one
--   /storecar          puts away the one they sit in, or the only one that is out

-- The player's car with the number they typed, or their first one.
local function chosen(player, number)
    return PersonalVehicle.GetOf(player)[math.tointeger(tonumber(number or 1)) or 0]
end

-- The car the player sits in when it is theirs, else the first of theirs that is out.
local function outside(player)
    local vehicle = player:GetVehicle()
    local personal = vehicle and PersonalVehicle.FromVehicle(vehicle)
    if personal and personal:GetOwner() == player then return personal end
    for _, other in ipairs(PersonalVehicle.GetOf(player)) do
        if other:IsOut() then return other end
    end
end

Command.Register('givecar', function(player, args)
    if not player or not args[1] then return end
    local personal, why = PersonalVehicle.Add(player, { model = args[1], name = args[1] })
    if not personal then return player:Notify('No new car: ' .. why) end
    personal:SetAccess('owner')
    player:Notify('The car is yours. Bring it with /callcar.')
end, { restricted = true })

Command.Register('cars', function(player)
    if not player then return end
    local lines = {}
    for number, personal in ipairs(PersonalVehicle.GetOf(player)) do
        local where = personal:IsOut() and 'out' or 'in the garage'
        if personal:GetState().destroyed then where = 'a wreck' end
        lines[#lines + 1] = ('%d. %s, %s'):format(number, personal:GetName() or 'Car', where)
    end
    player:Notify(#lines > 0 and table.concat(lines, '\n') or 'You have no car.')
end)

Command.Register('callcar', function(player, args)
    if not player then return end
    local personal = chosen(player, args[1])
    if not personal then return player:Notify('You have no such car.') end
    if personal:GetState().destroyed then personal:Repair() end
    personal:ShowOnMap()
    local vehicle, why = personal:Call():Await()
    player:Notify(vehicle and 'Your car is here.' or 'Your car cannot come: ' .. why)
end)

Command.Register('storecar', function(player)
    if not player then return end
    local personal = outside(player)
    if personal and personal:Store() then player:Notify('Your car is in the garage.') end
end)

-- No car comes to a player who sits in another one.
PersonalVehicle.OnCalling(function(personal, how)
    local owner = personal:GetOwner()
    if how == 'call' and owner and owner:GetVehicle() then return false end
end)
