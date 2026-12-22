-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- ROME VI: what LuaLS (Lua.runtime.plugin) reads of each script of a resource.
--
-- Scripts are Pluto, in .pluto and .lua files alike. LuaLS reads Lua, so this plugin hands it
-- the script with two passes applied, for LuaLS's analysis only (the file on disk is never
-- touched):
--
-- 1. The Pluto pass. Pluto's expressions that LuaLS does not know become Lua of the same
--    meaning (the table below, each row with a test line). Pluto's statements (class, switch,
--    enum, export, $define, ...) become plain blocks where that is simple, and a file that uses
--    them gets a `---@diagnostic disable` line for LuaLS's syntax errors: Pluto's own parser
--    (the ROME VI extension's check) reports the real ones.
-- 2. The in-game pass. LuaLS gives every file of a workspace the same globals; ROME VI does
--    not. The body of an in-game function, `InGameFunction(function(...) <body> end)` or
--    `InGameFunction(|...| -> <body>)`, runs in a player's game: it starts with
--    `local _ENV = _INGAME;`, so its names are the in-game globals.
--
-- A manifest (manifest.pluto or manifest.lua) has its own words, which the ROME VI extension
-- checks: LuaLS does not report them as undefined.
--
-- Installed by the ROME VI extension; it is rewritten when the extension updates. The plugin
-- is plain Lua that also compiles as Pluto (its tests run it on Pluto): it uses none of
-- Pluto's keywords as a name.

local INGAME = ' local _ENV = _INGAME;'
local MANIFEST = '---@diagnostic disable: undefined-global, lowercase-global\n'

-- LuaLS's syntax error codes, kept out of a file that uses Pluto's statements.
local SYNTAX_CODES = {
    'action-after-return', 'ambiguous-syntax', 'args-after-dots', 'assign-const-global',
    'block-after-else', 'break-outside', 'declare-const', 'err-assign-as-eq', 'err-do-as-then',
    'err-eq-as-assign', 'err-esc', 'err-nonstandard-symbol', 'err-then-as-do', 'exp-in-action',
    'index-in-func-name', 'jump-local-scope', 'keyword', 'malformed-number', 'miss-end',
    'miss-esc-x', 'miss-exp', 'miss-exponent', 'miss-field', 'miss-method', 'miss-name',
    'miss-sep-in-table', 'miss-space-between', 'miss-symbol', 'need-paren', 'no-visible-label',
    'set-const', 'unexpect-dots', 'unexpect-efunc-name', 'unexpect-gfunc-name',
    'unexpect-lfunc-name', 'unexpect-symbol', 'unknown-attribute', 'unknown-symbol',
    'unsupport-symbol',
}
local SUPPRESS = '---@diagnostic disable: ' .. table.concat(SYNTAX_CODES, ', ') .. '\n'

-- The Pluto pass's rewrites: what LuaLS is given instead, with a test line each (the
-- extension's tests run every row).
RomeviPlutoRewrites = {
    { name = 'interpolated string', before = 'local s = $"a {x} b"', after = 'local s = ("a " .. tostring(x) .. " b")' },
    { name = 'nil-coalescing', before = 'local y = a ?? b', after = 'local y = a or b' },
    { name = 'nil-coalescing assignment', before = 'a ??= b', after = 'a   = b' },
    { name = 'safe navigation', before = 'local y = a?.b', after = 'local y = a .b' },
    { name = 'safe index', before = 'local y = a?[1]', after = 'local y = a [1]' },
    { name = 'safe method call', before = 'local y = a?:b()', after = 'local y = a :b()' },
    { name = 'ternary', before = 'local y = c ? a : b', after = 'local y = c and a or b' },
    { name = 'power', before = 'local y = a ** 2', after = 'local y = a ^  2' },
    { name = 'power assignment', before = 'a **= 2', after = 'a ^=  2' },
    { name = 'not equal', before = 'local y = a != b', after = 'local y = a ~= b' },
    { name = 'not', before = 'local y = !a', after = 'local y = not a' },
    { name = 'spaceship', before = 'local y = a <=> b', after = 'local y = a -   b' },
    { name = 'walrus', before = 'if x := f() then end', after = 'if x == f() then end' },
    { name = 'pipe', before = 'local y = a |> f', after = 'local y = a or f' },
    { name = 'increment', before = 'a++', after = 'a+=1' },
    { name = 'in operator', before = 'local y = a in t', after = 'local y = a == t' },
    { name = 'in of a for', before = 'for k in pairs(t) do end', after = 'for k in pairs(t) do end' },
    { name = 'do for then', before = 'if a do end', after = 'if a then end' },
    { name = 'parameter type hints', before = 'local function f(a: string, b: ?number): int end', after = 'local function f(a        , b         )      end' },
    { name = 'local type hint', before = 'local x: number = 1', after = 'local x         = 1' },
    { name = 'default arguments', before = 'local function f(a = 1, b) end', after = 'local function f(a    , b) end' },
    { name = 'named arguments', before = 'f(a = 1, b = 2)', after = 'f(    1,     2)' },
    { name = 'export', before = 'export function f() end', after = '       function f() end' },
    { name = 'define', before = '$define X = 1', after = 'local   X = 1' },
    { name = 'compile-time if', before = '$if X then end', after = ' if X then end' },
    { name = 'destructuring', before = 'local { a, b } = t', after = 'local   a, b   = t' },
    { name = 'class', before = 'class Point\n    function __construct(x) self.x = x end\nend', after = 'Point = {} do\n    function Point:__construct(x) self.x = x end\nend' },
    { name = 'class extends', before = 'local class B extends A\n    static function make() return parent end\nend', after = 'local B = {} do\n           function B.make() return A end\nend' },
    { name = 'new', before = 'local p = new Point(1)', after = 'local p =     Point(1)' },
    { name = 'switch', before = 'switch x do\n    case 1: break\n    default: f()\nend', after = 'local _ = x do\n                 \n             f()\nend' },
    { name = 'enum', before = 'enum Color begin RED, GREEN = 5 end', after = 'local Color = { RED = 0, GREEN = 5 }' },
}

-- Pluto's operators, longest first: the list data/pluto-tokens.json holds (a test keeps them
-- equal), with Lua's own.
local OPERATORS = {
    '<<=', '>>=', '//=', '..=', '??=', '**=', '<=>', '!=', '**', '??', ':=', '->', '|>', '++',
    '+=', '-=', '*=', '/=', '%=', '^=', '|=', '&=',
    '...', '..', '==', '~=', '<=', '>=', '<<', '>>', '//', '::',
}
table.sort(OPERATORS, function(a, b) return #a > #b or (#a == #b and a < b) end)

local LUA_KEYWORDS = {
    'and', 'break', 'do', 'else', 'elseif', 'end', 'false', 'for', 'function', 'goto', 'if', 'in',
    'local', 'nil', 'not', 'or', 'repeat', 'return', 'then', 'true', 'until', 'while',
}
-- Pluto's keywords that compatible mode turns into plain names (data/pluto-tokens.json).
local PLUTO_KEYWORDS = { 'class', 'continue', 'enum', 'export', 'new', 'parent', 'switch' }

local function keywordSet(compatible)
    local set = { pluto_use = true }
    for _, word in ipairs(LUA_KEYWORDS) do set[word] = true end
    for _, word in ipairs(PLUTO_KEYWORDS) do
        set['pluto_' .. word] = true
        if not compatible then set[word] = true end
    end
    return set
end

--- A keyword's own word: `pluto_class` is `class`.
local function wordOf(token)
    if token and token.kind == 'keyword' then
        return (token.value:gsub('^pluto_(%l+)$', function(word)
            for _, keyword in ipairs(PLUTO_KEYWORDS) do
                if keyword == word then return word end
            end
        end))
    end
    return nil
end

--- The parts of `$"..."` between `from` and its closing quote: literal texts and code.
local function interpolation(text, from, quote)
    local parts, literal = {}, {}
    local j, n = from, #text
    while j <= n do
        local c = text:sub(j, j)
        if c == quote or c == '\n' then break end
        if c == '\\' then
            literal[#literal + 1] = text:sub(j, j + 1)
            j = j + 2
        elseif c == '{' then
            parts[#parts + 1] = { literal = table.concat(literal) }
            literal = {}
            local k = j + 1
            while k <= n do
                local d = text:sub(k, k)
                if d == '}' or d == '\n' then break end
                if d == '"' or d == "'" then
                    k = k + 1
                    while k <= n and text:sub(k, k) ~= d and text:sub(k, k) ~= '\n' do
                        k = k + (text:sub(k, k) == '\\' and 2 or 1)
                    end
                end
                k = k + 1
            end
            parts[#parts + 1] = { code = text:sub(j + 1, k - 1) }
            j = k + 1
        else
            literal[#literal + 1] = c
            j = j + 1
        end
    end
    parts[#parts + 1] = { literal = table.concat(literal) }
    return parts, j
end

--- The script's tokens: { kind, value, s, e } (offsets of its first and last character).
local function tokenize(text, compatible)
    local keywords = keywordSet(compatible)
    local tokens = {}
    local i, n = 1, #text
    local function push(kind, value, s, e, extra)
        local token = extra or {}
        token.kind, token.value, token.s, token.e = kind, value, s, e
        tokens[#tokens + 1] = token
    end
    while i <= n do
        local c = text:sub(i, i)
        if c:match('%s') then
            i = i + 1
        elseif text:sub(i, i + 1) == '--' then
            local level = text:match('^%[(=*)%[', i + 2)
            if level then
                local close = text:find(']' .. level .. ']', i + 2, true)
                i = close and close + #level + 2 or n + 1
            else
                i = (text:find('\n', i, true) or n) + 1
            end
        elseif c == '$' and (text:sub(i + 1, i + 1) == '"' or text:sub(i + 1, i + 1) == "'") then
            local quote = text:sub(i + 1, i + 1)
            local parts, close = interpolation(text, i + 2, quote)
            local e = text:sub(close, close) == quote and close or close - 1
            push('interpolated', text:sub(i, e), i, e, { parts = parts, quote = quote })
            i = e + 1
        elseif c == '"' or c == "'" then
            local j = i + 1
            while j <= n do
                local d = text:sub(j, j)
                if d == '\\' then j = j + 2
                elseif d == c or d == '\n' then break
                else j = j + 1 end
            end
            push('string', text:sub(i, j), i, math.min(j, n))
            i = j + 1
        elseif c == '[' and text:match('^%[=*%[', i) then
            local level = text:match('^%[(=*)%[', i)
            local close = text:find(']' .. level .. ']', i, true)
            local e = close and close + #level + 1 or n
            push('string', text:sub(i, e), i, e)
            i = e + 1
        elseif c:match('[%a_\128-\255]') then
            local word = text:match('^[%w_\128-\255]+', i)
            push(keywords[word] and 'keyword' or 'name', word, i, i + #word - 1)
            i = i + #word
        elseif c:match('%d') or (c == '.' and text:sub(i + 1, i + 1):match('%d')) then
            local number = text:match('^0[xX][%x_%.]*[pP][%+%-]?[%d_]+', i)
                or text:match('^0[xX][%x_%.]*', i)
                or text:match('^0[bBoO][%d_]*', i)
                or text:match('^[%d_]*%.?[%d_]*[eE][%+%-]?[%d_]+', i)
                or text:match('^[%d_]*%.?[%d_]*', i)
            push('number', number, i, i + #number - 1)
            i = i + #number
        else
            local symbol = c
            for _, operator in ipairs(OPERATORS) do
                if text:sub(i, i + #operator - 1) == operator then
                    symbol = operator
                    break
                end
            end
            push('symbol', symbol, i, i + #symbol - 1)
            i = i + #symbol
        end
    end
    return tokens
end

--- Whether the token at `i` is a keyword used as a field's or method's name (`t.end`).
local function isField(tokens, i)
    local before, after = tokens[i - 1], tokens[i + 1]
    if before and before.kind == 'symbol' and (before.value == '.' or before.value == ':') then
        return true
    end
    return after ~= nil and after.kind == 'symbol' and after.value == '='
end

--- The index after a type hint starting at `i` (`?number`, `string|number`, `{ x: number }`,
--- `function(a: string): int`, `(bool, int)`).
local function skipType(tokens, i)
    local t = tokens[i]
    if t and t.value == '?' then i = i + 1; t = tokens[i] end
    if not t then return i end
    if t.value == '(' or t.value == '{' then
        local open, close = t.value, t.value == '(' and ')' or '}'
        local depth = 0
        repeat
            local u = tokens[i]
            if u.value == open then depth = depth + 1 elseif u.value == close then depth = depth - 1 end
            i = i + 1
        until depth == 0 or i > #tokens
    elseif t.value == 'function' then
        i = skipType(tokens, i + 1)
        if tokens[i] and tokens[i].value == ':' then i = skipType(tokens, i + 1) end
    elseif t.kind == 'name' or t.value == 'nil' or t.kind == 'keyword' and (t.value == 'true' or t.value == 'false') then
        i = i + 1
        while tokens[i] and tokens[i].value == '.' and tokens[i + 1] and tokens[i + 1].kind == 'name' do i = i + 2 end
    else
        return i
    end
    if tokens[i] and tokens[i].value == '|' and tokens[i + 1] and tokens[i + 1].value ~= '->' then
        return skipType(tokens, i + 1)
    end
    return i
end

--- The `|` that closes the lambda parameters opened at `i` (`|a, b| ->`), or nil: names,
--- commas, type hints and default values between, then `->`.
local function lambdaClose(tokens, i)
    local j = i + 1
    while tokens[j] and tokens[j].value ~= '|' do
        local t = tokens[j]
        if t.kind == 'keyword' and t.value ~= 'nil' and t.value ~= 'true' and t.value ~= 'false' and t.value ~= 'function' then return nil end
        if t.value == ')' or t.value == ';' then return nil end
        j = j + 1
    end
    if tokens[j] and tokens[j + 1] and tokens[j + 1].value == '->' then return j end
    return nil
end

--- The Pluto pass over `text`. Returns its diffs and whether the file uses Pluto's statements.
local function plutoPass(text, compatible)
    local tokens = tokenize(text, compatible)
    local diffs = {}
    local statements = false
    local function replace(first, last, with)
        diffs[#diffs + 1] = { start = tokens[first].s, finish = tokens[last].e, text = with }
    end
    local function blank(first, last)
        local s, e = tokens[first].s, tokens[last].e
        diffs[#diffs + 1] = { start = s, finish = e, text = text:sub(s, e):gsub('[^\n]', ' ') }
    end
    local function insertBefore(index, with)
        diffs[#diffs + 1] = { start = tokens[index].s, finish = tokens[index].s - 1, text = with }
    end

    local stack = {}           -- open blocks: { kind = 'function' | 'if' | 'loop' | ..., name = ... }
    local parens = {}          -- open `(`: 'call' | 'params' | 'group'
    local expect = nil         -- what the header being read waits for: 'then', 'loop', 'switch'
    local params = false       -- the next `(` opens a parameter list
    local inLocal = false      -- reading the names of a `local` statement
    local i = 1

    local function top() return stack[#stack] end
    -- A block remembers how many `(` were open before it: inside a function given to a call,
    -- `a, b = 1` is an assignment, not the call's named argument.
    local function openBlock(block)
        block.parens = #parens
        stack[#stack + 1] = block
    end
    local function inCall()
        return parens[#parens] == 'call' and #parens > (top() and top().parens or 0)
    end
    local function nearest(kinds)
        for k = #stack, 1, -1 do
            local block = stack[k]
            if kinds[block.kind] then return block end
            if block.kind == 'function' then return nil end
        end
        return nil
    end

    -- The type hint and default value after a parameter or local name at `i`.
    local function hintsAfter(index, allowDefault)
        local first = index + 1
        local j = first
        if tokens[j] and tokens[j].value == ':' then j = skipType(tokens, j + 1) end
        if allowDefault and tokens[j] and tokens[j].value == '=' then
            local depth = 0
            j = j + 1
            while tokens[j] do
                local v = tokens[j].value
                if v == '(' or v == '{' or v == '[' then depth = depth + 1
                elseif v == ')' or v == '}' or v == ']' then
                    if depth == 0 then break end
                    depth = depth - 1
                elseif (v == ',' or v == '|') and depth == 0 then break end
                j = j + 1
            end
        end
        if j > first then blank(first, j - 1) end
        return j
    end

    while i <= #tokens do
        local t = tokens[i]
        local word = wordOf(t)
        local field = word and isField(tokens, i)
        local nextToken = tokens[i + 1]

        if t.kind == 'interpolated' then
            local out = {}
            for _, part in ipairs(t.parts) do
                if part.code then out[#out + 1] = 'tostring(' .. part.code .. ')'
                elseif part.literal ~= '' or #t.parts == 1 then out[#out + 1] = t.quote .. part.literal .. t.quote end
            end
            replace(i, i, '(' .. table.concat(out, ' .. ') .. ')')
            i = i + 1
        elseif t.kind == 'symbol' and t.value == '$' and nextToken and nextToken.s == t.e + 1 then
            statements = true
            local what = nextToken.value
            if what == 'define' then
                replace(i, i + 1, 'local' .. (' '):rep(#'$define' - #'local'))
                i = i + 2
            elseif what == 'type' or what == 'declare' or what == 'alias' then
                local line = t.s
                local j = i
                while tokens[j + 1] and not text:sub(line, tokens[j + 1].s):find('\n', 1, true) do j = j + 1 end
                blank(i, j)
                i = j + 1
            else
                blank(i, i)
                i = i + 1
            end
        elseif t.kind == 'keyword' and t.value == 'pluto_use' then
            statements = true
            local j = i
            while tokens[j + 1] and not text:sub(t.s, tokens[j + 1].s):find('\n', 1, true) do j = j + 1 end
            blank(i, j)
            i = j + 1
        elseif word == 'export' and not field then
            statements = true
            blank(i, i)
            i = i + 1
        elseif word == 'new' and not field then
            statements = true
            blank(i, i)
            i = i + 1
        elseif word == 'parent' and not field then
            statements = true
            local owner = nil
            for k = #stack, 1, -1 do if stack[k].kind == 'class' then owner = stack[k]; break end end
            replace(i, i, owner and owner.parent or 'self')
            i = i + 1
        elseif word == 'class' and not field then
            statements = true
            -- `class Name [extends Parent] [begin | do]`, or `class` alone (an expression).
            local j = i + 1
            local name = tokens[j] and tokens[j].kind == 'name' and tokens[j].value ~= 'extends' and tokens[j].value or nil
            if name then j = j + 1 end
            local parentName = nil
            if tokens[j] and tokens[j].value == 'extends' then
                local from = j + 1
                j = j + 2
                while tokens[j] and tokens[j].value == '.' and tokens[j + 1] do j = j + 2 end
                parentName = text:sub(tokens[from].s, tokens[j - 1].e)
            end
            if tokens[j] and (tokens[j].value == 'begin' or tokens[j].value == 'do') then j = j + 1 end
            replace(i, j - 1, (name and name .. ' = ' or '') .. '{} do')
            openBlock({ kind = 'class', name = name, parent = parentName })
            i = j
        elseif word == 'enum' and not field then
            statements = true
            local j = i + 1
            if wordOf(tokens[j]) == 'class' or (tokens[j] and tokens[j].value == 'class') then j = j + 1 end
            local name = tokens[j] and tokens[j].kind == 'name' and tokens[j].value ~= 'begin' and tokens[j].value or nil
            if name then j = j + 1 end
            local opener = tokens[j]
            if name and opener and (opener.value == 'begin' or opener.value == 'do') then
                replace(i, j, 'local ' .. name .. ' = {')
                j = j + 1
                -- Its names: `RED`, `GREEN = 5`, separated by commas, up to `end`.
                while tokens[j] and tokens[j].value ~= 'end' do
                    local entry = tokens[j]
                    if entry.kind == 'name' and not (tokens[j + 1] and tokens[j + 1].value == '=') then
                        diffs[#diffs + 1] = { start = entry.e + 1, finish = entry.e, text = ' = 0' }
                    end
                    j = j + 1
                end
                if tokens[j] then replace(j, j, '}') end
                i = j + 1
            else
                openBlock({ kind = 'enum' })
                i = j + 1
            end
        elseif word == 'switch' and not field then
            statements = true
            replace(i, i, 'local _ =')
            expect = 'switch'
            i = i + 1
        elseif t.kind == 'name' and (t.value == 'case' or t.value == 'default') and top() and top().kind == 'switch' then
            -- `case <value>:` and `default:`, up to the `:` at this depth.
            local j, depth = i + 1, 0
            while tokens[j] and not (depth == 0 and tokens[j].value == ':') do
                local v = tokens[j].value
                if v == '(' or v == '{' or v == '[' then depth = depth + 1 elseif v == ')' or v == '}' or v == ']' then depth = depth - 1 end
                j = j + 1
            end
            if tokens[j] then blank(i, j); i = j + 1 else i = i + 1 end
        elseif t.kind == 'name' and t.value == 'instanceof' then
            statements = true
            replace(i, i, '==')
            i = i + 1
        elseif t.kind == 'name' and top() and top().kind == 'class' and nextToken and nextToken.value == 'function'
            and (t.value == 'static' or t.value == 'public' or t.value == 'private' or t.value == 'protected') then
            blank(i, i)
            if t.value == 'static' then top().static = true end
            i = i + 1
        elseif word == 'function' and not field then
            local owner = top() and top().kind == 'class' and top() or nil
            if owner and owner.name and nextToken and nextToken.kind == 'name' and not (tokens[i + 2] and (tokens[i + 2].value == '.' or tokens[i + 2].value == ':')) then
                insertBefore(i + 1, owner.name .. (owner.static and '.' or ':'))
            end
            if owner then owner.static = nil end
            openBlock({ kind = 'function' })
            params = true
            i = i + 1
        elseif t.kind == 'symbol' and t.value == '(' then
            local before = tokens[i - 1]
            if params then
                parens[#parens + 1] = 'params'
                params = false
                -- Each parameter's type hint and default value.
                local j = i + 1
                while tokens[j] and tokens[j].value ~= ')' do
                    if tokens[j].kind == 'name' or tokens[j].value == '...' then j = hintsAfter(j, true) else j = j + 1 end
                end
                i = j
            else
                local call = before and (before.kind == 'name' or before.value == ')' or before.value == ']' or before.kind == 'string')
                parens[#parens + 1] = call and 'call' or 'group'
                i = i + 1
            end
        elseif t.kind == 'symbol' and t.value == ')' then
            local kind = table.remove(parens)
            i = i + 1
            -- A function's return type: `): int`.
            if kind == 'params' and tokens[i] and tokens[i].value == ':' then
                local j = skipType(tokens, i + 1)
                if j > i then blank(i, j - 1) end
                i = j
            end
        elseif t.kind == 'name' and nextToken and nextToken.value == '=' and inCall()
            and tokens[i - 1] and (tokens[i - 1].value == '(' or tokens[i - 1].value == ',') then
            -- A named argument: `f(a = 1)`.
            blank(i, i + 1)
            i = i + 2
        elseif t.kind == 'name' and nextToken and nextToken.value == '=' and top() and top().kind == 'class' and top().name
            and not (tokens[i - 1] and (tokens[i - 1].value == '.' or tokens[i - 1].value == ':' or tokens[i - 1].value == ',' or tokens[i - 1].value == 'local')) then
            -- A field of the class body: `x = 1`.
            insertBefore(i, top().name .. '.')
            i = i + 1
        elseif t.kind == 'symbol' and t.value == '|' and lambdaClose(tokens, i) then
            -- A lambda's parameters `|a: T, b = 1| ->`: their hints go.
            local close = lambdaClose(tokens, i)
            local j = i + 1
            while j < close do
                if tokens[j].kind == 'name' then j = hintsAfter(j, true) else j = j + 1 end
            end
            i = close + 2
        elseif word == 'local' then
            inLocal = true
            if nextToken and nextToken.value == '{' then
                -- Destructuring: `local { a, b } = t`.
                statements = true
                local j = i + 1
                while tokens[j] and tokens[j].value ~= '}' do j = j + 1 end
                blank(i + 1, i + 1)
                if tokens[j] then blank(j, j) end
                i = i + 2
            else
                i = i + 1
            end
        elseif inLocal and t.kind == 'name' and nextToken and nextToken.value == ':'
            and tokens[i - 1] and (tokens[i - 1].value == 'local' or tokens[i - 1].value == ',') then
            i = hintsAfter(i, false)
        elseif word == 'if' or word == 'elseif' then
            if word == 'if' and not field then openBlock({ kind = 'if' }) end
            expect = 'then'
            i = i + 1
        elseif word == 'then' then
            expect = nil
            i = i + 1
        elseif word == 'while' or word == 'for' then
            expect = 'loop'
            i = i + 1
        elseif word == 'do' and not field then
            if expect == 'then' then
                replace(i, i, 'then')
            else
                openBlock({ kind = expect == 'loop' and 'loop' or expect == 'switch' and 'switch' or 'do' })
            end
            expect = nil
            i = i + 1
        elseif word == 'repeat' then
            openBlock({ kind = 'loop' })
            i = i + 1
        elseif (word == 'end' or word == 'until') and not (tokens[i - 1] and tokens[i - 1].value == '.') then
            table.remove(stack)
            i = i + 1
        elseif word == 'break' then
            local block = nearest({ loop = true, switch = true })
            if block and block.kind == 'switch' then blank(i, i) end
            i = i + 1
        elseif word == 'in' and expect ~= 'loop' then
            replace(i, i, '==')
            i = i + 1
        elseif t.kind == 'symbol' then
            local v = t.value
            local with = ({
                ['??='] = '  =', ['??'] = 'or', ['**='] = '^= ', ['**'] = '^ ', ['!='] = '~=',
                ['<=>'] = '-  ', [':='] = '==', ['|>'] = 'or', ['++'] = '+=1',
            })[v]
            if with then
                replace(i, i, with)
            elseif v == '!' then
                replace(i, i, 'not ')
            elseif v == '?' and nextToken and nextToken.s == t.e + 1 and (nextToken.value == '.' or nextToken.value == '[' or nextToken.value == ':') then
                blank(i, i)
            elseif v == '?' then
                -- `c ? a : b`: the `:` at this depth that is not a method call's.
                local j, depth = i + 1, 0
                while tokens[j] do
                    local u = tokens[j]
                    if u.value == '(' or u.value == '{' or u.value == '[' then depth = depth + 1
                    elseif u.value == ')' or u.value == '}' or u.value == ']' then
                        if depth == 0 then j = nil; break end
                        depth = depth - 1
                    elseif depth == 0 and u.value == ':' then
                        local after = tokens[j + 2]
                        if not (tokens[j + 1] and tokens[j + 1].kind == 'name' and after and (after.value == '(' or after.kind == 'string' or after.value == '{')) then break end
                    elseif depth == 0 and (u.value == ',' or u.kind == 'keyword' and (u.value == 'then' or u.value == 'do' or u.value == 'end')) then
                        j = nil
                        break
                    end
                    j = j + 1
                end
                if j and tokens[j] then
                    replace(i, i, 'and')
                    replace(j, j, 'or')
                end
            end
            if v == '=' or v == ';' then inLocal = false end
            i = i + 1
        else
            i = i + 1
        end
        if t.kind == 'keyword' and t.value ~= 'local' then inLocal = false end
    end
    return diffs, statements, tokens
end

--- The in-game pass: `local _ENV = _INGAME;` at the start of each in-game function body.
local function inGamePass(tokens)
    local diffs = {}
    for i = 1, #tokens do
        local t = tokens[i]
        local before = tokens[i - 1]
        local open = tokens[i + 1]
        if t.kind == 'name' and t.value == 'InGameFunction' and open and open.value == '('
            and not (before and before.kind == 'symbol' and (before.value == '.' or before.value == ':')) then
            local first = tokens[i + 2]
            if first and first.value == 'function' then
                -- `function [name](...)`: after the parameter list.
                local j = i + 3
                if tokens[j] and tokens[j].kind == 'name' then j = j + 1 end
                if tokens[j] and tokens[j].value == '(' then
                    while tokens[j] and tokens[j].value ~= ')' do j = j + 1 end
                    if tokens[j] then diffs[#diffs + 1] = { start = tokens[j].e + 1, finish = tokens[j].e, text = INGAME } end
                end
            elseif first and first.value == '|' then
                -- `|...| -> do`: after `do`; `|...| -> expression`: wrapped in a function.
                local j = i + 3
                while tokens[j] and tokens[j].value ~= '|' do j = j + 1 end
                local arrow = tokens[j + 1]
                if arrow and arrow.value == '->' then
                    local body = tokens[j + 2]
                    if body and body.value == 'do' then
                        diffs[#diffs + 1] = { start = body.e + 1, finish = body.e, text = INGAME }
                    elseif body then
                        local k, depth = j + 2, 0
                        while tokens[k] do
                            local v = tokens[k].value
                            if v == '(' or v == '{' or v == '[' then depth = depth + 1
                            elseif v == ')' or v == '}' or v == ']' then
                                if depth == 0 then break end
                                depth = depth - 1
                            elseif v == ',' and depth == 0 then break end
                            k = k + 1
                        end
                        diffs[#diffs + 1] = { start = body.s, finish = body.s - 1, text = ' (function()' .. INGAME .. ' return ' }
                        local close = tokens[k] and tokens[k].s or tokens[#tokens].e + 1
                        diffs[#diffs + 1] = { start = close, finish = close - 1, text = ' end)()' }
                    end
                end
            end
        end
    end
    return diffs
end

--- Whether the resource `path` is in has `compatible_mode 'on'` in its manifest.
local function compatibleOf(path)
    local dir = path:match('^(.*)/[^/]*$')
    for _ = 1, 16 do
        if not dir then return false end
        for _, name in ipairs({ 'manifest.pluto', 'manifest.lua' }) do
            local ok, file = pcall(io.open, dir .. '/' .. name, 'r')
            if ok and file then
                local text = file:read('a') or ''
                file:close()
                return text:match("compatible_mode%s*%(?%s*['\"]on['\"]") ~= nil
            end
        end
        dir = dir:match('^(.*)/[^/]*$')
    end
    return false
end

--- Both passes over a script's text: the diffs LuaLS applies, in order, none overlapping.
function RomeviLower(text, compatible)
    local diffs, statements, tokens = plutoPass(text, compatible)
    for _, diff in ipairs(inGamePass(tokens)) do diffs[#diffs + 1] = diff end
    if statements then diffs[#diffs + 1] = { start = 1, finish = 0, text = SUPPRESS } end
    table.sort(diffs, function(a, b)
        if a.start ~= b.start then return a.start < b.start end
        return a.finish < b.finish
    end)
    -- Two insertions at one place become one (LuaLS sorts its diffs, not stably).
    local merged = {}
    for _, diff in ipairs(diffs) do
        local last = merged[#merged]
        if last and last.start == diff.start and last.finish < last.start and diff.finish < diff.start then
            last.text = last.text .. diff.text
        elseif last and last.finish < last.start and diff.start == last.start then
            merged[#merged] = { start = diff.start, finish = diff.finish, text = last.text .. diff.text }
        else
            merged[#merged + 1] = diff
        end
    end
    return merged
end

---@param uri string
---@param text string
function OnSetText(uri, text)
    local furi = require 'file-uri'
    local ok, path = pcall(furi.decode, uri)
    if not ok or not path then return nil end
    path = path:gsub('\\', '/')
    local name = path:match('[^/]*$')
    if name == 'manifest.pluto' or name == 'manifest.lua' then
        return { { start = 1, finish = 0, text = MANIFEST } }
    end
    local diffs = RomeviLower(text, compatibleOf(path))
    if #diffs == 0 then return nil end
    return diffs
end
