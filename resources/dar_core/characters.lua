local MAX_CHARACTERS = 3
MySQL.query('CREATE TABLE IF NOT EXISTS dar_characters (identifier TEXT PRIMARY KEY, profile TEXT NOT NULL, slot INTEGER NOT NULL, metadata TEXT NOT NULL, UNIQUE(profile,slot))', {})
MySQL.query('CREATE TABLE IF NOT EXISTS dar_character_profiles (profile TEXT PRIMARY KEY, selected_slot INTEGER NOT NULL)', {})
local function profile(id)
    if GetGameMode() ~= 'free-roam' then return nil end
    local identifier = GetPlayerIdentifiers(id)[1]
    if type(identifier) == 'string' and (identifier:match('^leonida:%d+$') or identifier:match('^discord:%d+$')) then return identifier end
end
local function remember(owner, slot)
    return {query='INSERT INTO dar_character_profiles VALUES (?,?) ON CONFLICT(profile) DO UPDATE SET selected_slot=excluded.selected_slot',values={owner,slot}}
end
local function validName(name)
    return type(name)=='string' and #name>=2 and #name<=24 and name:match("^[A-Za-z][A-Za-z '-]*[A-Za-z]$") ~= nil
end
local function birthday(date)
    if type(date)~='string' then return false end
    local y,m,d=date:match('^(%d%d%d%d)%-(%d%d)%-(%d%d)$')
    y,m,d=tonumber(y),tonumber(m),tonumber(d)
    if not y or y<1900 or y>tonumber(os.date('%Y')) or not m or m<1 or m>12 then return false end
    local days={31,28,31,30,31,30,31,31,30,31,30,31}
    if y%4==0 and (y%100~=0 or y%400==0) then days[2]=29 end
    return d>=1 and d<=days[m]
end
local function appearance(value)
    if type(value)~='table' or (value.model~='jason' and value.model~='lucia') then return nil end
    local result={model=value.model,components={}}
    if value.components~=nil then
        if type(value.components)~='table' then return nil end
        local count=0
        for key,part in pairs(value.components) do
            count=count+1
            local slot=tonumber(key)
            if count>12 or not DAR.Integer(slot,11) or type(part)~='table' or not DAR.Integer(part.drawable,255) or not DAR.Integer(part.texture,63) then return nil end
            result.components[tostring(slot)]={drawable=part.drawable,texture=part.texture}
        end
    end
    return result
end
local function available(value)
    return type(value)=='table' and value.model=='lucia'
end
local function entryData(data, respawn)
    local result=DAR.Copy(data)
    result.selection=nil
    result.spawn=nil
    local spawn=respawn or DAR.GetConfig().RoleplaySpawn
    if type(spawn)=='table' and type(spawn.position)=='table' and #spawn.position==3 and type(spawn.heading)=='number' and spawn.heading==spawn.heading and math.abs(spawn.heading)<=math.pi*2 then
        local valid=true
        for _,value in ipairs(spawn.position) do if type(value)~='number' or value~=value or math.abs(value)>30000 then valid=false end end
        if valid and spawn.position[3]>=-1000 and spawn.position[3]<=10000 then result.spawn={position={spawn.position[1],spawn.position[2],spawn.position[3]},heading=spawn.heading} end
    end
    return result
end
-- Trusted server resources only. Re-enter the existing character through a new
-- host-generated selection nonce; never recreate or reset its stored record.
function DAR.RespawnPlayer(id, spawn)
    local owner=profile(id)
    local player=owner and DAR.GetPlayerFromId(id)
    if not player or not player.isReady() then return false end
    local slot=MySQL.scalar('SELECT selected_slot FROM dar_character_profiles WHERE profile=?',{owner})
    if not DAR.Integer(slot,MAX_CHARACTERS) or slot==0
        or player.getIdentifier()~=owner..':character:'..slot then return false end
    local data=entryData(player.getData(),spawn)
    if not data.spawn or not available(data.appearance) then return false end
    player.setReady(false)
    TriggerClientEvent('dar:characterSelected',id,slot,data)
    return true
end
DAR.RegisterServerCallback('character:list',function(id,reply)
    local owner=profile(id)
    if not owner then reply(false,'verified Roleplay sign-in required'); return end
    local rows=MySQL.query('SELECT slot,metadata FROM dar_characters WHERE profile=? ORDER BY slot',{owner})
    local output={}
    for _,row in ipairs(rows) do
        local metadata=json.decode(row.metadata)
        output[#output+1]={slot=row.slot,name=metadata.firstName..' '..metadata.lastName,appearance=metadata.appearance,dateOfBirth=metadata.dateOfBirth,available=available(metadata.appearance)}
    end
    local selected=MySQL.scalar('SELECT selected_slot FROM dar_character_profiles WHERE profile=?',{owner})
    reply(true,output,MAX_CHARACTERS,selected)
end)
DAR.RegisterServerCallback('character:create',function(id,reply,slot,fields)
    local owner=profile(id)
    if not owner or DAR.GetPlayerFromId(id) then reply(false,'character already selected or sign-in required');return end
    if not DAR.Integer(slot,MAX_CHARACTERS) or slot==0 or type(fields)~='table' or not validName(fields.firstName) or not validName(fields.lastName) or not birthday(fields.dateOfBirth) then reply(false,'invalid character details');return end
    local skin=appearance(fields.appearance)
    if not skin then reply(false,'invalid appearance');return end
    if not available(skin) then reply(false,'Jason is temporarily unavailable online. Choose Lucia.');return end
    if MySQL.scalar('SELECT slot FROM dar_characters WHERE profile=? AND slot=?',{owner,slot}) then reply(false,'slot already used');return end
    local identifier=owner..':character:'..slot
    local metadata={firstName=fields.firstName,lastName=fields.lastName,dateOfBirth=fields.dateOfBirth,appearance=skin}
    local config=DAR.GetConfig()
    local data={name=fields.firstName..' '..fields.lastName,identity=metadata,appearance=skin,accounts={cash=config.StartingCash,bank=config.StartingBank},inventory={},job={name='unemployed',grade=0,duty=false}}
    MySQL.transaction({
        {query='INSERT INTO dar_characters VALUES (?,?,?,?)',values={identifier,owner,slot,json.encode(metadata)}},
        DAR.SaveStatement(identifier,data),
        remember(owner,slot)
    })
    DAR.LoadPlayer(id,{identifier=identifier,record=data})
    data=entryData(data)
    TriggerClientEvent('dar:characterSelected',id,slot,data)
    reply(true,data)
end)
DAR.RegisterServerCallback('character:select',function(id,reply,slot)
    local owner=profile(id)
    if not owner or DAR.GetPlayerFromId(id) or not DAR.Integer(slot,MAX_CHARACTERS) or slot==0 then reply(false,'invalid selection');return end
    local identifier=MySQL.scalar('SELECT identifier FROM dar_characters WHERE profile=? AND slot=?',{owner,slot})
    local data=identifier and MySQL.scalar('SELECT data FROM dar_players WHERE identifier=?',{identifier})
    if not data then reply(false,'character not found');return end
    data=json.decode(data)
    if not available(data.appearance) then reply(false,'This Jason profile is saved but temporarily unavailable online. Choose or create a Lucia character.');return end
    MySQL.transaction({remember(owner,slot)})
    DAR.LoadPlayer(id,{identifier=identifier,record=data})
    data=entryData(data)
    TriggerClientEvent('dar:characterSelected',id,slot,data)
    reply(true,data)
end)
