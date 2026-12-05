-- SPDX-License-Identifier: GPL-3.0-or-later
-- API compatibility adapter. Queries execute on the host's SQLite database.
local host = MySQL
local api = { Sync = {}, Async = {}, backend = 'sqlite' }
local stored = {}

local function statement(query, parameters)
    if math.type(query) == 'integer' then query = stored[query] end
    assert(type(query) == 'string' and #query <= 65536, 'SQL string or valid stored query ID required')
    parameters = parameters or {}
    assert(type(parameters) == 'table', 'parameters must be a table')
    local output, values, position, positional, named = {}, {}, 1, 0, false
    while position <= #query do
        local ch, pair = query:sub(position,position), query:sub(position,position+1)
        if ch == "'" or ch == '"' or ch == '`' or ch == '[' then
            local closing = ch == '[' and ']' or ch
            local start = position
            position = position + 1
            while position <= #query do
                if query:sub(position,position) == closing then
                    position = position + 1
                    if closing ~= ']' and query:sub(position,position) == closing then position = position + 1 else break end
                else position = position + 1 end
            end
            output[#output+1] = query:sub(start,position-1)
        elseif pair == '--' or pair == '/*' then
            local finish = query:find(pair == '--' and '\n' or '*/',position+2,true)
            local ending = finish and finish + (pair == '--' and 0 or 1) or #query
            output[#output+1] = query:sub(position,ending)
            position = ending + 1
        elseif ch == '@' then
            local name = query:sub(position+1):match('^[A-Za-z_][A-Za-z0-9_]*')
            assert(name and positional == 0, 'unsupported or mixed SQL parameter syntax')
            named = true
            local value = parameters['@'..name]
            if value == nil then value = parameters[name] end
            assert(value ~= nil, 'missing named SQL parameter')
            output[#output+1], values[#values+1] = '?', value
            position = position + #name + 1
        elseif ch == '?' then
            assert(not named and not query:sub(position+1,position+1):match('%d'), 'mixed or numbered SQL parameters unsupported')
            positional = positional + 1
            assert(parameters[positional] ~= nil, 'missing positional SQL parameter')
            values[#values+1], output[#output+1] = parameters[positional], '?'
            position = position + 1
        else
            output[#output+1] = ch
            position = position + 1
        end
    end
    return table.concat(output), values
end

for name, operation in pairs({execute='update',fetchAll='query',fetchScalar='scalar',insert='insert'}) do
    api.Sync[name] = function(query, parameters)
        local sql, values = statement(query, parameters)
        return host[operation](sql, values)
    end
    api.Async[name] = function(query, parameters, callback)
        assert(callback == nil or type(callback) == 'function', 'callback must be callable')
        local sql, values = statement(query, parameters)
        SetTimeout(0, function()
            local result = host[operation](sql, values)
            if callback then callback(result) end
        end)
    end
end
function api.Sync.store(query)
    assert(type(query) == 'string' and #query <= 65536 and #stored < 256, 'stored query limit or invalid SQL')
    stored[#stored+1] = query
    return #stored
end
function api.Async.store(query, callback)
    assert(type(callback) == 'function', 'callback required')
    local id = api.Sync.store(query)
    SetTimeout(0, function() callback(id) end)
end
function api.Sync.transaction(queries, parameters)
    assert(type(queries) == 'table' and #queries <= 64, 'transaction statement limit')
    local batch = {}
    for _, entry in ipairs(queries) do
        local sql, values
        if type(entry) == 'table' then sql, values = statement(entry.query, entry.parameters or entry.values or parameters)
        else sql, values = statement(entry, parameters) end
        batch[#batch+1] = {query=sql,values=values}
    end
    local ok = pcall(host.transaction, batch)
    return ok
end
function api.Async.transaction(queries, parameters, callback)
    assert(callback == nil or type(callback) == 'function', 'callback must be callable')
    local copy = json.decode(json.encode(queries))
    local values = parameters and json.decode(json.encode(parameters)) or {}
    SetTimeout(0, function()
        local result = api.Sync.transaction(copy, values)
        if callback then callback(result) end
    end)
end
function api.ready(callback)
    assert(type(callback) == 'function', 'callback required')
    SetTimeout(0, callback)
end
exports('getSharedObject', function() return api end)
exports('getBackend', function() return 'sqlite' end)
exports('is_ready', function() return true end)
for name, method in pairs({mysql_execute='execute',mysql_fetch_all='fetchAll',mysql_fetch_scalar='fetchScalar',mysql_insert='insert',mysql_store='store',mysql_transaction='transaction'}) do
    exports(name, api.Async[method])
end
