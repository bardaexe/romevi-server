-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Vector2, Vector3, Vector4 (3.30): values, not objects. Two vectors with the same numbers are
-- equal, and a vector never changes.
--
-- For the other files: api.Vector(n, ...) makes one; api.AsVector(n, where, index, value, name)
-- takes an argument that must be a vector of n numbers, or a table with its fields (1.6).
local api = ...
local sqrt, format, floor, type, select = math.sqrt, string.format, math.floor, type, select

local FIELDS = { 'x', 'y', 'z', 'w' }
local classes = {}

local function shown(n)
    if n == floor(n) and n > -1e15 and n < 1e15 then return format('%.1f', n) end
    return format('%.14g', n)
end

local function make(n, ...)
    local values = { ... }
    for i = 1, n do values[i] = values[i] + 0.0 end
    return classes[n]:New(values)
end
api.Vector = make

function api.AsVector(n, where, index, value, name)
    local class = 'Vector' .. n
    if api.Is(value, class) then return value end
    if type(value) == 'table' and not api.ClassOf(value) then
        local numbers = {}
        for i = 1, n do
            local field = value[FIELDS[i]]
            if type(field) ~= 'number' then
                api.Fail('%s: argument %d%s must be a %s, or a table with numbers %s', where, index,
                    name and (' (' .. name .. ')') or '', class, table.concat(FIELDS, ', ', 1, n))
            end
            numbers[i] = field
        end
        return make(n, table.unpack(numbers, 1, n))
    end
    return api.Arg(where, index, value, class, name)
end

for n = 2, 4 do
    local name = 'Vector' .. n
    local V = api.Value(name, { var = 'v', noun = name })
    classes[n] = V

    local function numbers(v) return api.Data(v) end
    local function same(where, other)
        return api.Arg(where, 1, other, name, 'other')
    end

    V:Call(function(...)
        for i = 1, n do
            api.Arg(name, i, (select(i, ...)), 'number', FIELDS[i])
        end
        return make(n, ...)
    end)

    for i = 1, n do
        V:Property(FIELDS[i], function(v) return numbers(v)[i] end)
    end

    local function operand(op, value)
        if not api.Is(value, name) then
            api.Fail('%s %s: both sides must be %ss, not %s and %s', name, op, name,
                api.ClassOf(value) or type(value), name)
        end
        return numbers(value)
    end

    V:Operator('__add', function(a, b)
        local x, y, out = operand('+', a), operand('+', b), {}
        for i = 1, n do out[i] = x[i] + y[i] end
        return make(n, table.unpack(out, 1, n))
    end)
    V:Operator('__sub', function(a, b)
        local x, y, out = operand('-', a), operand('-', b), {}
        for i = 1, n do out[i] = x[i] - y[i] end
        return make(n, table.unpack(out, 1, n))
    end)
    V:Operator('__unm', function(a)
        local x, out = numbers(a), {}
        for i = 1, n do out[i] = -x[i] end
        return make(n, table.unpack(out, 1, n))
    end)
    V:Operator('__mul', function(a, b)
        local vector, factor = a, b
        if type(a) == 'number' then vector, factor = b, a end
        if type(factor) ~= 'number' then
            api.Fail('%s *: a %s is multiplied by a number, not by %s', name, name, api.ClassOf(factor) or type(factor))
        end
        local x, out = numbers(vector), {}
        for i = 1, n do out[i] = x[i] * factor end
        return make(n, table.unpack(out, 1, n))
    end)
    V:Operator('__div', function(a, b)
        if type(b) ~= 'number' or not api.Is(a, name) then
            api.Fail('%s /: a %s is divided by a number', name, name)
        end
        local x, out = numbers(a), {}
        for i = 1, n do out[i] = x[i] / b end
        return make(n, table.unpack(out, 1, n))
    end)
    V:Operator('__eq', function(a, b)
        if not api.Is(a, name) or not api.Is(b, name) then return false end
        local x, y = numbers(a), numbers(b)
        for i = 1, n do
            if x[i] ~= y[i] then return false end
        end
        return true
    end)

    V:ToString(function(v)
        local x, parts = numbers(v), {}
        for i = 1, n do parts[i] = shown(x[i]) end
        return name .. '(' .. table.concat(parts, ', ') .. ')'
    end)

    local function length(x)
        local sum = 0.0
        for i = 1, n do sum = sum + x[i] * x[i] end
        return sqrt(sum)
    end

    V:Method('Length', function(v) return length(numbers(v)) end)
    V:Method('Normalized', function(v)
        local x = numbers(v)
        local size = length(x)
        if size == 0 then return v end
        local out = {}
        for i = 1, n do out[i] = x[i] / size end
        return make(n, table.unpack(out, 1, n))
    end)
    V:Method('Distance', function(v, other)
        local x, y, sum = numbers(v), numbers(same('v:Distance', other)), 0.0
        for i = 1, n do sum = sum + (x[i] - y[i]) ^ 2 end
        return sqrt(sum)
    end)
    V:Method('Dot', function(v, other)
        local x, y, sum = numbers(v), numbers(same('v:Dot', other)), 0.0
        for i = 1, n do sum = sum + x[i] * y[i] end
        return sum
    end)
    if n == 3 then
        V:Method('Cross', function(v, other)
            local a, b = numbers(v), numbers(same('v:Cross', other))
            return make(3, a[2] * b[3] - a[3] * b[2], a[3] * b[1] - a[1] * b[3], a[1] * b[2] - a[2] * b[1])
        end)
    end
    V:Method('Unpack', function(v) return table.unpack(numbers(v), 1, n) end)
    if n >= 3 then
        V:Method('ToVector2', function(v) local x = numbers(v) return make(2, x[1], x[2]) end)
    end
    if n == 4 then
        V:Method('ToVector3', function(v) local x = numbers(v) return make(3, x[1], x[2], x[3]) end)
    end

    V:Transfer(function(v) return table.unpack(numbers(v), 1, n) end, function(...) return make(n, ...) end)

    api.ToJson = api.ToJson or {}
    api.ToJson[name] = function(v)
        local x, out = numbers(v), {}
        for i = 1, n do out[FIELDS[i]] = x[i] end
        return out
    end
end
