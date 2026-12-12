-- vector2, vector3, vector4 (and vec2, vec3, vec4, vec, quat) as FiveM scripts use them:
-- fields x, y, z, w; + - * / and unary -; == by value; #v is the length, so #(a - b) is the
-- distance between two points. They are tables: JSON and events carry them as { x=, y=, z= }.
local sqrt, type, setmetatable, rawequal, select = math.sqrt, type, setmetatable, rawequal, select
local names = { 'x', 'y', 'z', 'w' }
local metas = {}

local function make(size, ...)
    local v = {}
    for i = 1, size do
        local part = select(i, ...)
        if type(part) ~= 'number' then
            error(('vector%d takes %d numbers'):format(size, size), 3)
        end
        v[names[i]] = part + 0.0
    end
    return setmetatable(v, metas[size])
end

local function size_of(v)
    local meta = type(v) == 'table' and getmetatable(v)
    return meta and meta.__size
end

for size = 2, 4 do
    local meta = { __size = size, __name = 'vector' .. size }
    local function each(a, b, apply)
        local sa, sb = size_of(a), size_of(b)
        if sa and sb then
            if sa ~= sb then error('vectors of different sizes', 3) end
            local out = {}
            for i = 1, size do out[i] = apply(a[names[i]], b[names[i]]) end
            return make(size, out[1], out[2], out[3], out[4])
        end
        local out = {}
        for i = 1, size do
            out[i] = sa and apply(a[names[i]], b) or apply(a, b[names[i]])
        end
        return make(size, out[1], out[2], out[3], out[4])
    end
    meta.__add = function(a, b) return each(a, b, function(p, q) return p + q end) end
    meta.__sub = function(a, b) return each(a, b, function(p, q) return p - q end) end
    meta.__mul = function(a, b) return each(a, b, function(p, q) return p * q end) end
    meta.__div = function(a, b) return each(a, b, function(p, q) return p / q end) end
    meta.__unm = function(a) return each(a, -1, function(p, q) return p * q end) end
    meta.__eq = function(a, b)
        if rawequal(a, b) then return true end
        if size_of(a) ~= size_of(b) then return false end
        for i = 1, size do
            if a[names[i]] ~= b[names[i]] then return false end
        end
        return true
    end
    meta.__len = function(a)
        local sum = 0.0
        for i = 1, size do sum = sum + a[names[i]] * a[names[i]] end
        return sqrt(sum)
    end
    meta.__tostring = function(a)
        local parts = {}
        for i = 1, size do parts[i] = ('%g'):format(a[names[i]]) end
        return ('vector%d(%s)'):format(size, table.concat(parts, ', '))
    end
    -- v.xy, v.xyz: the first parts as a smaller vector; v[1]: a part by its place.
    meta.__index = function(a, key)
        if type(key) == 'number' then return rawget(a, names[key]) end
        if key == 'xy' then return make(2, a.x, a.y) end
        if key == 'xyz' and size > 3 then return make(3, a.x, a.y, a.z) end
        return nil
    end
    metas[size] = meta
end

function vector2(x, y) return make(2, x, y) end
function vector3(x, y, z) return make(3, x, y, z) end
function vector4(x, y, z, w) return make(4, x, y, z, w) end
vec2, vec3, vec4 = vector2, vector3, vector4
function quat(w, x, y, z) return make(4, x, y, z, w) end
function vec(...)
    local count = select('#', ...)
    if count == 1 then return (...) + 0.0 end
    if count < 2 or count > 4 then error('vec takes 1 to 4 numbers', 2) end
    return make(count, ...)
end
-- norm(v): the same direction, one long.
function norm(v)
    local length = #v
    if length == 0 then return v end
    return v / length
end
