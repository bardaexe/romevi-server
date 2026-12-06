local DAR = exports.dar_core:getSharedObject()
local cooling = {}
assert(DAR.Integer(PhoneConfig.MaxContacts, 64) and PhoneConfig.MaxContacts > 0)
assert(DAR.Integer(PhoneConfig.MaxMessages, 200) and PhoneConfig.MaxMessages > 0)
assert(DAR.Integer(PhoneConfig.RequestMilliseconds, 60000) and PhoneConfig.RequestMilliseconds >= 250)
MySQL.query('CREATE TABLE IF NOT EXISTS dar_phone_numbers (id INTEGER PRIMARY KEY AUTOINCREMENT, identifier TEXT NOT NULL UNIQUE)', {})
MySQL.query('CREATE TABLE IF NOT EXISTS dar_phone_contacts (owner TEXT NOT NULL, number TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY(owner,number))', {})
MySQL.query('CREATE TABLE IF NOT EXISTS dar_phone_messages (id INTEGER PRIMARY KEY AUTOINCREMENT, owner TEXT NOT NULL, sender TEXT NOT NULL, recipient TEXT NOT NULL, body TEXT NOT NULL)', {})
MySQL.query('CREATE INDEX IF NOT EXISTS dar_phone_message_owner ON dar_phone_messages(owner,id)', {})

local function clean(value, maximum)
    if type(value) ~= 'string' or #value > maximum or value:find('[%c]') or not utf8.len(value) then return nil end
    value = value:match('^%s*(.-)%s*$')
    return value ~= '' and value or nil
end
local function number(id) return ('555-%06d'):format(id) end
local function identifier(value)
    if type(value) ~= 'string' then return nil end
    local digits = value:match('^555%-(%d%d%d%d%d%d)$')
    return digits and MySQL.scalar('SELECT identifier FROM dar_phone_numbers WHERE id=?', { tonumber(digits) }) or nil
end
local function ownNumber(owner)
    local id = MySQL.scalar('SELECT id FROM dar_phone_numbers WHERE identifier=?', { owner })
    if not id then
        if MySQL.scalar('SELECT coalesce(max(id),0) FROM dar_phone_numbers', {}) >= 999999 then return nil end
        id = MySQL.insert('INSERT INTO dar_phone_numbers(identifier) VALUES (?)', { owner })
    end
    if not DAR.Integer(id, 999999) or id == 0 then return nil end
    return number(id)
end
local function page(value)
    return DAR.Integer(value, 49) and value or 0
end
local function snapshot(player, args)
    local owner = player.getIdentifier()
    local data = player.getData()
    local identity = data.identity or {}
    local own = ownNumber(owner)
    if not own then return nil end
    local mp, cp = page(args.messagePage), math.min(page(args.contactPage), 7)
    local messages = MySQL.query('SELECT id,sender,recipient,body FROM dar_phone_messages WHERE owner=? ORDER BY id DESC LIMIT 4 OFFSET ?', { owner, mp * 4 })
    local contacts = MySQL.query('SELECT number,name FROM dar_phone_contacts WHERE owner=? ORDER BY name,number LIMIT 8 OFFSET ?', { owner, cp * 8 })
    return {
        number = own, name = (identity.firstName or '') .. ' ' .. (identity.lastName or ''),
        cash = data.accounts.cash, bank = data.accounts.bank, job = data.job,
        messages = messages, contacts = contacts, messagePage = mp, contactPage = cp,
        messageCount = MySQL.scalar('SELECT count(*) FROM dar_phone_messages WHERE owner=?', { owner }),
        contactCount = MySQL.scalar('SELECT count(*) FROM dar_phone_contacts WHERE owner=?', { owner }),
        transferAvailable = type(DAR.TransferBank) == 'function'
    }
end
local function online(owner)
    for _, id in ipairs(DAR.GetActivePlayers()) do
        local player = DAR.GetPlayerFromId(id)
        if player.getIdentifier() == owner then return id end
    end
end
local function refresh(owner)
    local id = online(owner)
    if id then TriggerClientEvent('dar:phoneChanged', id) end
end
RegisterNetEvent('dar:phoneRequest', function(request, operation, args)
    local id = source
    if not DAR.Integer(request, 1000000000) or request == 0 or type(operation) ~= 'string' or type(args) ~= 'table' then return end
    local function reply(ok, value) TriggerClientEvent('dar:phoneResponse', id, request, ok, value) end
    local player = DAR.GetPlayerFromId(id)
    if GetGameMode() ~= 'free-roam' or not player or not player.isReady() or not player.getIdentifier() then reply(false, 'Select and enter a Roleplay character first.'); return end
    if cooling[id] then reply(false, 'Please wait before trying again.'); return end
    local token = {}; cooling[id] = token
    SetTimeout(PhoneConfig.RequestMilliseconds, function() if cooling[id] == token then cooling[id] = nil end end)
    if PhoneConfig.RequiredItem then
        local item = player.getInventoryItem(PhoneConfig.RequiredItem)
        if not item or item.count < 1 then reply(false, 'You need a phone in your inventory.'); return end
    end
    local owner = player.getIdentifier()
    local own = ownNumber(owner)
    if not own then reply(false, 'Phone numbers are unavailable.'); return end
    if operation == 'contact' then
        local name, destination = clean(args.name, 48), identifier(args.number)
        if not name or not destination then reply(false, 'Enter a contact name and an existing phone number.'); return end
        local exists = MySQL.scalar('SELECT number FROM dar_phone_contacts WHERE owner=? AND number=?', { owner, args.number })
        if not exists and MySQL.scalar('SELECT count(*) FROM dar_phone_contacts WHERE owner=?', { owner }) >= PhoneConfig.MaxContacts then reply(false, 'Your contacts are full.'); return end
        MySQL.update('INSERT INTO dar_phone_contacts(owner,number,name) VALUES (?,?,?) ON CONFLICT(owner,number) DO UPDATE SET name=excluded.name', { owner, args.number, name })
    elseif operation == 'deleteContact' then
        if not identifier(args.number) then reply(false, 'Invalid phone number.'); return end
        MySQL.update('DELETE FROM dar_phone_contacts WHERE owner=? AND number=?', { owner, args.number })
    elseif operation == 'message' then
        local destination, text = identifier(args.number), clean(args.text, 240)
        if not destination or not text then reply(false, 'Enter an existing number and a message of at most 240 bytes.'); return end
        local statements = {}
        local owners = owner == destination and { owner } or { owner, destination }
        for _, mailbox in ipairs(owners) do
            statements[#statements + 1] = { query = 'INSERT INTO dar_phone_messages(owner,sender,recipient,body) VALUES (?,?,?,?)', values = { mailbox, own, args.number, text } }
            statements[#statements + 1] = { query = 'DELETE FROM dar_phone_messages WHERE owner=? AND id NOT IN (SELECT id FROM dar_phone_messages WHERE owner=? ORDER BY id DESC LIMIT ?)', values = { mailbox, mailbox, PhoneConfig.MaxMessages } }
        end
        MySQL.transaction(statements)
        refresh(destination)
        local target = online(destination)
        if target and target ~= id then
            TriggerClientEvent('dar:chatLine', target, { author = 'Phone', system = true, text = 'New message from ' .. own })
        end
    elseif operation == 'transfer' then
        local destination = identifier(args.number)
        local target = destination and online(destination)
        if type(DAR.TransferBank) ~= 'function' then reply(false, 'Bank transfers are unavailable.'); return end
        if not target or not DAR.TransferBank(id, target, args.amount) then reply(false, 'Transfer refused. Check the recipient, amount and available balance.'); return end
        refresh(destination)
        TriggerClientEvent('dar:chatLine', target, { author = 'Phone', system = true, text = ('Received $%d in your bank account from %s'):format(args.amount, own) })
    elseif operation == 'duty' then
        player.setDuty(not player.getJob().duty)
    elseif operation ~= 'get' then reply(false, 'Unknown phone action.'); return end
    local data = snapshot(player, args)
    if data then reply(true, data) else reply(false, 'Phone service unavailable.'); end
end)
AddEventHandler('playerDropped', function() cooling[source] = nil end)
