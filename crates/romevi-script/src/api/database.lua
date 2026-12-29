-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Database (3.19): SQL on the resources' database: SQLite, MySQL, MariaDB or PostgreSQL, as the
-- server's owner chose. The thread that calls waits for the answer (1.9), and the other threads
-- run meanwhile. The server registers the primitives
-- (crates/romevi-server/src/resources/api/database.rs): P.sql, P.sqlTransaction, P.sqlColumns and
-- P.sqlCreate take whether to answer at once (`now`) first; they return true, whether it went
-- well and the result or why not, or false and a function that returns the same once it is there.
local api, P = ...
local type, ipairs, pairs, tostring, mathtype = type, ipairs, pairs, tostring, math.type
local running = coroutine.running
local concat, sort = table.concat, table.sort

local Database = api.Group('Database')
local SQL, STATEMENTS = 65536, 64
-- The most threads of a resource that wait for the database: it may have 128 in all.
local WAITING = 64

local function server(where)
    if not P.sql then api.Fail('%s: the database needs the server', where) end
end

local function sql(where, index, text)
    api.Arg(where, index, text, 'string', 'sql')
    if #text > SQL then api.Fail('%s: argument %d (sql) is %d bytes; at most %d', where, index, #text, SQL) end
    return text
end

-- The values of the placeholders: a list of nil, booleans, numbers and strings. Lua keeps no nil
-- at the end of a list ({ 'a', nil } holds one value), so a list is open: the server gives every
-- ? past its last value NULL. A list from table.pack says its count in n, and has exactly those.
local function params(where, index, list)
    api.Arg(where, index, list, 'table?', 'params')
    local values = {}
    if list == nil then return values end
    local n = 0
    for k in pairs(list) do
        if k ~= 'n' and (mathtype(k) ~= 'integer' or k < 1) then
            api.Fail('%s: argument %d (params) is a list of values, one for each ?, but has the key %s', where, index, tostring(k))
        end
        if k ~= 'n' and k > n then n = k end
    end
    local count = list.n
    if count ~= nil then
        if mathtype(count) ~= 'integer' or count < n then
            api.Fail('%s: argument %d (params): n counts the values (as table.pack gives it), at least %d, not %s',
                where, index, n, tostring(count))
        end
        n = count
    end
    for i = 1, n do
        local value = list[i]
        local kind = type(value)
        if value ~= nil and kind ~= 'boolean' and kind ~= 'number' and kind ~= 'string' then
            api.Fail('%s: argument %d (params): value %d must be a string, a number, a boolean or nil, not a %s',
                where, index, i, api.ClassOf(value) or kind)
        end
        values[i] = value
    end
    values.n, values.open = n, count == nil
    return values
end

-- Whether a call has to be answered before anything else runs: while the scripts load (what they
-- register has to be there when the next resource starts), in a handler that still decides
-- (return false, Event.Cancel), where nothing may wait, and when many threads wait already.
local waiting = 0
local function atOnce()
    if P.loading or waiting >= WAITING or not api.CanWait() then return true end
    local handling = P.handling
    return handling ~= nil and handling.thread == running() and (handling.cancellable or handling.asks)
end

-- What `job(now, ...)` answers, waited for.
local function answered(where, job, ...)
    local there, ok, result = job(atOnce(), ...)
    if not there then
        local take = ok
        waiting = waiting + 1
        repeat
            api.Wait(0, where)
            there, ok, result = take()
        until there
        waiting = waiting - 1
    end
    if not ok then api.Fail('%s: %s', where, result) end
    return result
end

local function run(operation, where, text, list)
    sql(where, 1, text)
    local values = params(where, 2, list)
    server(where)
    return answered(where, P.sql, operation, text, values)
end

Database:Function('Query', function(text, list) return run('query', 'Database.Query', text, list) end)
Database:Function('Scalar', function(text, list) return run('scalar', 'Database.Scalar', text, list) end)
Database:Function('Insert', function(text, list) return run('insert', 'Database.Insert', text, list) end)
Database:Function('Execute', function(text, list) return run('execute', 'Database.Execute', text, list) end)

-- A table's columns, or nil when there is no such table: P.sqlColumns(name).
local function columns(where, name, argument)
    api.Arg(where, 1, name, 'string', argument)
    if #name == 0 or #name > SQL then
        api.Fail('%s: argument 1 (%s) is a table\'s name, 1 to %d bytes', where, argument, SQL)
    end
    server(where)
    return answered(where, P.sqlColumns, name)
end

Database:Function('HasTable', function(name) return columns('Database.HasTable', name, 'name') ~= nil end)
Database:Function('Columns', function(name) return columns('Database.Columns', name, 'table') end)

Database:Function('Transaction', function(statements)
    local where = 'Database.Transaction'
    api.Arg(where, 1, statements, 'table', 'statements')
    api.WholeList(where, 'statements', statements)
    if #statements > STATEMENTS then
        api.Fail('%s: at most %d statements, not %d', where, STATEMENTS, #statements)
    end
    local list = {}
    for i, statement in ipairs(statements) do
        local here = ('%s: statement %d'):format(where, i)
        if type(statement) ~= 'table' then
            api.Fail("%s is { sql = '...', params = { ... } }, not a %s", here, type(statement))
        end
        for k in pairs(statement) do
            if k ~= 'sql' and k ~= 'params' then api.Unknown(here, k, { 'sql', 'params' }) end
        end
        list[i] = { sql = sql(here, 1, statement.sql), params = params(here, 2, statement.params) }
    end
    server(where)
    return answered(where, P.sqlTransaction, list)
end)

Database:Function('GetType', function()
    server('Database.GetType')
    return P.sqlType
end)

Database:Function('CreateTable', function(name, columns)
    local where = 'Database.CreateTable'
    api.Arg(where, 1, name, 'string', 'name')
    api.Arg(where, 2, columns, 'table', 'columns')
    api.WholeList(where, 'columns', columns)
    for i, column in ipairs(columns) do
        if type(column) ~= 'table' or api.ClassOf(column) then
            api.Fail("%s: column %d is { name = '...', type = '...' }, not a %s", where, i, api.ClassOf(column) or type(column))
        end
    end
    server(where)
    return answered(where, P.sqlCreate, name, columns)
end)

-- A name in SQL: one every database takes, in the quotes they all take.
local function quoted(where, name)
    local why = P.sqlName(name)
    if why then api.Fail('%s: %s', where, why) end
    return '"' .. name .. '"'
end

-- The columns of `row` in order, in quotes, and their values; `keys` as a set of quoted names.
local function rowOf(where, row, keys)
    local names, values, isKey = {}, {}, {}
    for name in pairs(row) do
        if type(name) ~= 'string' then
            api.Fail('%s: argument 2 (row) has a value for each column by its name, but has the key %s', where, tostring(name))
        end
        names[#names + 1] = name
    end
    if #names == 0 then api.Fail('%s: argument 2 (row) is empty', where) end
    sort(names)
    for i, name in ipairs(names) do
        values[i], names[i] = row[name], quoted(where, name)
    end
    for i, key in ipairs(keys) do
        if type(key) ~= 'string' or row[key] == nil then
            api.Fail('%s: argument 3 (keys): %s is no column of the row', where, tostring(key))
        end
        keys[i] = quoted(where, key)
        isKey[keys[i]] = true
    end
    return names, values, isKey
end

Database:Function('Save', function(name, row, keys)
    local where = 'Database.Save'
    api.Arg(where, 1, name, 'string', 'table')
    api.Arg(where, 2, row, 'table', 'row')
    if type(keys) == 'string' then keys = { keys } end
    api.Arg(where, 3, keys, 'table', 'keys')
    keys = { table.unpack(api.WholeList(where, 'keys', keys)) }
    if #keys == 0 then api.Fail('%s: argument 3 (keys) names the columns that tell rows apart', where) end
    server(where)
    local into = quoted(where, name)
    local names, values, isKey = rowOf(where, row, keys)
    local mysql = P.sqlType == 'mysql'
    local marks, changes = {}, {}
    for i, column in ipairs(names) do
        marks[i] = '?'
        if not isKey[column] then
            changes[#changes + 1] = mysql and ('%s = VALUES(%s)'):format(column, column)
                or ('%s = excluded.%s'):format(column, column)
        end
    end
    local text = ('INSERT INTO %s (%s) VALUES (%s) '):format(into, concat(names, ', '), concat(marks, ', '))
    if mysql then
        -- A row that is there with nothing to change stays as it is.
        if #changes == 0 then changes[1] = ('%s = %s'):format(keys[1], keys[1]) end
        text = text .. 'ON DUPLICATE KEY UPDATE ' .. concat(changes, ', ')
    else
        text = text .. ('ON CONFLICT (%s) DO '):format(concat(keys, ', '))
            .. (#changes == 0 and 'NOTHING' or 'UPDATE SET ' .. concat(changes, ', '))
    end
    run('execute', where, text, values)
end)
