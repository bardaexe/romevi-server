local DAR = exports.dar_core:getSharedObject()
local config = DAR.GetConfig()
MySQL.query('CREATE TABLE IF NOT EXISTS dar_jobs (name TEXT PRIMARY KEY, data TEXT NOT NULL)', {})
MySQL.query('CREATE TABLE IF NOT EXISTS dar_societies (name TEXT PRIMARY KEY, balance INTEGER NOT NULL CHECK(balance >= 0))', {})
for name, job in pairs(config.Jobs) do
    MySQL.insert('INSERT OR IGNORE INTO dar_jobs VALUES (?,?)', { name, json.encode(job) })
    MySQL.insert('INSERT OR IGNORE INTO dar_societies VALUES (?,0)', { name })
end
CreateThread(function()
    while true do
        Wait(config.PaycheckMilliseconds)
        for _, id in ipairs(DAR.GetActivePlayers()) do
            local player = DAR.GetPlayerFromId(id)
            local job = player.getJob()
            local data = MySQL.scalar('SELECT data FROM dar_jobs WHERE name=?', { job.name })
            local definition = data and json.decode(data)
            local grade = definition and definition.grades[tostring(job.grade)]
            if grade and (job.duty or job.name == 'unemployed') then player.addAccountMoney('bank', grade.salary) end
        end
    end
end)
exports('getSocietyBalance', function(name)
    return MySQL.scalar('SELECT balance FROM dar_societies WHERE name=?', { name })
end)
exports('depositSociety', function(id, amount)
    local player = DAR.GetPlayerFromId(id)
    if not player or not DAR.Integer(amount, config.MaxBalance) or amount == 0 then return false end
    local job = player.getJob()
    local data = player.getData()
    if not job.duty or data.accounts.cash < amount then return false end
    local balance = MySQL.scalar('SELECT balance FROM dar_societies WHERE name=?', { job.name })
    if not balance or balance + amount > config.MaxBalance then return false end
    data.accounts.cash = data.accounts.cash - amount
    return player.commit(data, {{ query='UPDATE dar_societies SET balance=balance+? WHERE name=?', values={amount,job.name} }})
end)
