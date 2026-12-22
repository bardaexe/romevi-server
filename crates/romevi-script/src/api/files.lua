-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Files (3.40): a resource's own files on the server, for maps, saved layouts and other
-- documents too large for Storage. Everything returns at once. The server registers the
-- primitives (crates/romevi-server/src/resources/api/files.rs) and checks names and limits:
-- P.filesRead(name), P.filesWrite(name, bytes), P.filesList(folder), P.filesDelete(name) and
-- P.filesExists(name) each give true and the result, or false and why.
local api, P = ...

local Files = api.Group('Files')

local function server(where)
    if not P.filesRead then api.Fail('%s: files need the server', where) end
end

-- Runs a primitive and raises with what the server says is wrong.
local function run(where, primitive, ...)
    server(where)
    local ok, result = P[primitive](...)
    if not ok then api.Fail('%s: %s', where, result) end
    return result
end

Files:Function('Write', function(name, text)
    local where = 'Files.Write'
    api.Arg(where, 1, name, 'string', 'name')
    api.Arg(where, 2, text, 'string', 'text')
    run(where, 'filesWrite', name, text)
end)

Files:Function('Read', function(name)
    local where = 'Files.Read'
    api.Arg(where, 1, name, 'string', 'name')
    return run(where, 'filesRead', name)
end)

Files:Function('Exists', function(name)
    local where = 'Files.Exists'
    api.Arg(where, 1, name, 'string', 'name')
    return run(where, 'filesExists', name)
end)

Files:Function('Delete', function(name)
    local where = 'Files.Delete'
    api.Arg(where, 1, name, 'string', 'name')
    return run(where, 'filesDelete', name)
end)

Files:Function('List', function(folder)
    local where = 'Files.List'
    api.Arg(where, 1, folder, 'string?', 'folder')
    return run(where, 'filesList', folder)
end)
