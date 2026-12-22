-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Every form of Pluto the grammar test checks (it is never run).
class Point
    function __construct(x, y)
        self.x = x
        self.y = y
    end

    static function origin()
        return new Point(0, 0)
    end
end

class Point3 extends Point
    function __construct(x, y, z)
        parent:__construct(x, y)
        self.z = z
    end
end

enum Color begin
    RED,
    GREEN = 5,
end

enum class Suit begin HEARTS, SPADES end

local function describe(value: ?number, label: string = "value"): string
    switch value do
        case 1:
            return "one"
        default:
            break
    end
    return $"{label} is {value}"
end

local add = |a, b| -> a + b
local run = |x| -> do
    return x * 2
end

local p = new Point(1, 2)
local name = p?.name ?? "nobody"
local bigger = p.x > 1 ? "big" : "small"
local same = p.x != p.y
local power = 2 ** 10
local order = 1 <=> 2
local piped = "abc" |> string.upper
local count = 0
count++
count += 2
count -= 1
count *= 3
count //= 2
count %= 7
count ^= 2
count **= 1
local text = "a"
text ..= "b"
local maybe = nil
maybe ??= 4
local flags = 0
flags |= 1
flags &= 3
flags <<= 2
flags >>= 1
local million = 1_000_000
local binary = 0b1010
local octal = 0o17
if same := p.x then print(same) end
for i = 1, 3 do
    if i == 2 then continue end
end
print(5 in { 5 }, p instanceof Point)
export function exported() end
pluto_use class
local { x, y } = p
