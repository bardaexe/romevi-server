-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Database (3.19): SQL on the server's SQLite database. Everything returns at once (1.9): the
-- server answers from its own disk within the query's 100 ms. The server registers the
-- primitive (crates/romevi-server/src/resources/storage.rs): P.sql(operation, sql, params) gives
-- true and the result, or false and why; P.sqlTransaction(statements) the same for a list of
-- { sql, params }; P.sqlColumns(name) true and a table's columns (nil when there is none).
local api, P = ...
local type, ipairs, pairs, tostring, mathtype = type, ipairs, pairs, tostring, math.type

local Database = api.Group('Database')
local SQL, STATEMENTS = 65536, 64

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

local function run(operation, where, text, list)
    sql(where, 1, text)
    local values = params(where, 2, list)
    server(where)
    local ok, result = P.sql(operation, text, values)
    if not ok then api.Fail('%s: %s', where, result) end
    return result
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
    local ok, result = P.sqlColumns(name)
    if not ok then api.Fail('%s: %s', where, result) end
    return result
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
    local ok, why = P.sqlTransaction(list)
    if not ok then api.Fail('%s: %s', where, why) end
    return true
end)
