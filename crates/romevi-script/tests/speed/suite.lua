-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

-- The speed report's cases (tests/speed.rs): plain Lua, so every runtime compiles it. The test
-- gives `clock` (seconds as a float), `rust` (a Rust function that does nothing) and
-- `report(name, milliseconds)`.
local clock, rust, report = ...
local RUNS = 5

local function bench(name, case)
    local best = math.huge
    for _ = 1, RUNS do
        local started = clock()
        case()
        local took = clock() - started
        if took < best then best = took end
    end
    report(name, best * 1000)
end

local function fib(n) if n < 2 then return n end return fib(n - 1) + fib(n - 2) end
bench('fib(30) calls', function() fib(30) end)
bench('integer loop, 20 M', function()
    local sum = 0
    for i = 1, 20000000 do sum = sum + i % 7 end
end)
bench('float math, 5 M', function()
    local sum = 0.0
    for i = 1, 5000000 do sum = sum + math.sin(i) * 0.5 end
end)
bench('array appends, 400 k', function()
    local list = {}
    for i = 1, 400000 do list[#list + 1] = i end
end)
bench('hash writes, 2 M', function()
    local map = {}
    for i = 1, 2000000 do map['k' .. (i % 1000)] = i end
end)
bench('field reads, 10 M', function()
    local point = { x = 1, y = 2 }
    local sum = 0
    for _ = 1, 10000000 do sum = sum + point.x + point.y end
end)
bench('method calls, 5 M', function()
    local Counter = {}
    Counter.__index = Counter
    function Counter:add(n) self.value = self.value + n end
    local counter = setmetatable({ value = 0 }, Counter)
    for i = 1, 5000000 do counter:add(i) end
end)
bench('closures, 3 M', function()
    local sum = 0
    for i = 1, 3000000 do
        local get = function() return i end
        sum = sum + get()
    end
end)
bench('string building, 100 k', function()
    local parts = {}
    for i = 1, 100000 do parts[#parts + 1] = 'item' .. i end
    local _ = table.concat(parts, ',')
end)
bench('string.format, 500 k', function()
    for i = 1, 500000 do local _ = string.format('%d:%s:%.2f', i, 'x', i / 3) end
end)
bench('gsub, 200 k', function()
    for _ = 1, 200000 do local _ = ('key=value;other=thing'):gsub('(%w+)=(%w+)', '%2=%1') end
end)
bench('pcall, 3 M', function()
    local nothing = function() end
    for _ = 1, 3000000 do pcall(nothing) end
end)
bench('a call into Rust, 2 M', function()
    for _ = 1, 2000000 do rust() end
end)
bench('coroutine switches, 1 M', function()
    local switch = coroutine.wrap(function() while true do coroutine.yield() end end)
    for _ = 1, 1000000 do switch() end
end)
bench('pairs, 200 keys x 20 k', function()
    local map = {}
    for i = 1, 200 do map['k' .. i] = i end
    local sum = 0
    for _ = 1, 20000 do for _, value in pairs(map) do sum = sum + value end end
end)
bench('table.sort, 200 k', function()
    local list = {}
    local seed = 42
    for i = 1, 200000 do
        seed = (seed * 1103515245 + 12345) % 2147483648
        list[i] = seed
    end
    table.sort(list)
end)
