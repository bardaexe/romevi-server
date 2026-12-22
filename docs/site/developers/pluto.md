---
title: "The language: Pluto"
description: What Pluto adds to Lua, what is different in ROME VI, the library additions, compatible mode for scripts written as plain Lua, file names and editors.
audience: developers
order: 6
section: Scripting
---

# The language: Pluto

Resources are written in **Pluto**, a superset of Lua 5.5: every Lua 5.5 script is a Pluto script,
and Pluto adds classes, `switch`, enums, short functions, text with values in it and more library
functions. This server runs Pluto 0.14.0, and so do [in-game functions](in-game-functions.md).

You can write plain Lua and never use what is on this page. The other guides do.

## What is different in ROME VI

Pluto has documentation of its own. Three things in it are not so here:

**Some libraries are not there.** A resource runs in a [sandbox](server-scripts.md#the-sandbox).

| Not in ROME VI | Use instead |
| --- | --- |
| `json` | [`Json`](ref:class/Json) |
| `http`, `socket`, `url` | [`Http`](ref:class/Http), on the server |
| `io`, `os.remove`, `os.rename` and the rest of `os` but its clocks | [`Resource.LoadFile`](ref:function/Resource.LoadFile) to read, [Storage](storage.md) to keep |
| `vector3` | [`Vector3`](ref:class/Vector3) |
| `scheduler`, `coroutine.sleep`, `os.sleep` | [`Thread.Create`](ref:function/Thread.Create) and [`Thread.Wait`](ref:function/Thread.Wait) |
| `crypto`, `base32`, `base58`, `base64`, `bigint`, `buffer`, `canvas`, `cat`, `ffi`, `regex`, `wasm`, `xml`, `assert` (the library), `*` | Nothing takes their place |
| A `__gc` metamethod | It is never called: free things when your code is done with them, or in `Resource.OnStopping` |
| `debug`, `package`, `load`, `loadfile`, `dofile`, `collectgarbage`, `string.dump` | Nothing: a script cannot load code |
| `dumpvar`, `exportvar` | [`Json.Encode`](ref:function/Json.Encode) to see what a table holds |
| `callonce`, `wcall`, `newuserdata` | Nothing |

**Tables have no methods.** Pluto's documentation writes `t:insert(x)` and `t:contains(x)`. Here a
table is only a table: write `table.insert(t, x)` and `table.contains(t, x)`. Strings do have
methods, as in Lua: `name:upper()`, `line:split(',')`.

**`$` runs little while compiling.** `$math.max(1, 2)`, `$tonumber('5')` and `$tostring(5)` are
worked out when the script is compiled, and `$define` names a constant. `$include` and calls into
any other library are refused.

## The syntax

Each sample is a whole script. The API's own classes ([`Player`](ref:class/Player) and the others)
are ROME VI's, not Pluto classes: get their objects as the guides say, never with `new` or
`extends`.

### Text with values in it

`$"..."` puts the value of each `{...}` in the text, as `tostring` writes it:

```lua
-- pluto
Player.OnSpawned(function(player)
    print($"{player.Name} is here, {Player.Count()} on the server")
end)
```

### switch

`case` takes one value or several. End each case with `break` or `return`, or the next one runs
too:

```lua
-- pluto
Command.Register('kit', function(player, args)
    if not player then return 'Players only' end
    switch args[1] do
        case 'heal':
            player:SetHealth(200)
            break
        case 'armour', 'armor':
            player:SetArmour(100)
            break
        default:
            return 'Usage: kit heal, or kit armour'
    end
    return 'Done'
end)
```

A `local` between two cases needs a block of its own (`do ... end`), and a method call after
`case` needs parentheses around it. A `switch` can also give a value, with arrows:

```lua
-- pluto
Command.Register('place', function(player, args)
    local place = tonumber(args[1])
    return switch place do
        case 1 -> 'first'
        case 2 -> 'second'
        default -> 'not on the podium'
    end
end)
```

### Classes

`function` inside a class is a method, and `self` is the object. `__construct` runs when `new`
makes one; `public` before its parameter keeps the value in the object. `extends` builds on
another class, and `parent` reaches it:

```lua
-- pluto
local class Job
    pay = 50

    function __construct(public name)
    end

    function describe()
        return $"{self.name} pays {self.pay}"
    end
end

local class NightJob extends Job
    pay = 80

    function describe()
        return parent:describe() .. ', at night'
    end
end

local jobs = { new Job('Courier'), new NightJob('Guard') }

Command.Register('jobs', function()
    for _, job in ipairs(jobs) do
        print(job:describe())
    end
end)
```

Write `local class`: `class` alone makes a global. `private` and `protected` in place of `public`
keep a field out of other code's reach, and `job instanceof NightJob` asks what an object is.

### Enums

Names for numbers. They count from 1, or from the number you give. `enum class` keeps the names
behind the enum's own; without `class` they are names by themselves:

```lua
-- pluto
enum class State begin
    WAITING,
    RUNNING,
    OVER
end

local state = State.WAITING

Command.Register('begin', function()
    if state != State.WAITING then return 'It has begun already' end
    state = State.RUNNING
    return 'Go'
end)
```

An enum is local to the file or the block that declares it.

### continue

Skips to the next turn of the loop. It does not work inside a `switch`:

```lua
-- pluto
Command.Register('healall', function()
    for _, player in ipairs(Player.All()) do
        if not player:IsSpawned() then continue end
        player:SetHealth(200)
    end
end)
```

### Short functions

`|parameters| -> value` is a function that returns the value. With `do ... end` it has a whole
body:

```lua
-- pluto
Player.OnLeft(|player| -> print(player.Name, 'left'))

Key.OnPressed('F5', |player| -> do
    player:SetHealth(200)
    print(player.Name, 'healed')
end)
```

A short function returns its value. In a hook that asks, returning `false` refuses.

### Values that may be missing

`a ?? b` is `a`, or `b` when `a` is nil. `a?.b` is `a.b`, or nil when `a` is nil:

```lua
-- pluto
Command.Register('car', function(player)
    if not player then return 'Players only' end
    local model = player:GetVehicle()?.Model ?? 'none'
    return $"Your vehicle's model: {model}"
end)
```

The API's objects stay closed: a name a class does not have is still an error, with `?.` too.

`condition ? a : b` chooses between two values. A method call between `?` and `:` needs
parentheses around it. `:=` keeps a value while asking about it:

```lua
-- pluto
Command.Register('who', function(player)
    if not player then return 'The console' end
    if vehicle := player:GetVehicle() then
        print(player.Name, 'sits in', vehicle)
    end
    return player:IsAdmin() ? 'An admin' : 'A player'
end)
```

### Default and named arguments

A parameter's default is used when the argument is nil. A function the compiler has seen in the
same file can be called with its parameters' names:

```lua
-- pluto
local function equip(player, health = 200, armour = 100)
    player:SetHealth(health)
    player:SetArmour(armour)
end

Player.OnSpawned(function(player)
    equip(player, armour = 50)
end)
```

### Shorter assignments and comparisons

`+=`, `-=`, `*=`, `/=`, `//=`, `%=`, `..=` and `??=` change a variable in place, `!=` is `~=`,
`!` is `not`, and `**` is a power of whole numbers:

```lua
-- pluto
local kills = {}

Player.OnDied(function(player, death)
    local killer = death.killer
    if killer and killer != player then
        kills[killer] ??= 0
        kills[killer] += 1
    end
end)

Player.OnLeft(function(player)
    kills[player] = nil
end)
```

### Taking tables apart, and looking in them

`local [a, b] = list` takes a list's first values and `local { a, b } = t` the fields of those
names. `for list as value do` goes over values alone. `value in t` says whether a table holds a
value, and `text in line` whether a string holds another:

```lua
-- pluto
local settings = { greeting = 'Welcome', colours = { 'red', 'blue' } }
local { greeting, colours } = settings

Command.Register('colour', function(player, args)
    local [wanted] = args
    if wanted and wanted in colours then
        return $"{greeting}, {wanted}"
    end
    for colours as colour do
        print('You can pick', colour)
    end
end)
```

### Type hints

`local price: number = 100` and `function pay(amount: number)` say what a value should be. The
compiler warns where it sees another type; nothing is checked while the script runs.

The `arena` example resource that comes with the server uses a class, an enum, a `switch` and
`$"..."` in a whole team deathmatch.

## Library additions

What Pluto adds to Lua's libraries and ROME VI keeps. Every one is there on the server; in a
player's game there is no `os`.

<!-- pluto-additions:start -->

### Globals

| Name | What it does |
|---|---|
| `range(start, end?, step?)` | Returns a table of integers from start to end in steps of step; with one argument, from 1 to that argument. |
| `compareversions(a, b)` | Compares two version strings and returns a negative, zero or positive integer; pre-releases sort below finals. |
| `utonumber(e, base?)` | The same as tonumber: a server and a game always read numbers with a point. |
| `utostring(v)` | The same as tostring: a server and a game always write numbers with a point. |

### `string`

| Name | What it does |
|---|---|
| `string.casefold(s1, s2)` | Returns true if s1 and s2 are equal when capitalization is ignored. |
| `string.contains(s, substring)` | Returns true if s contains substring, taken as plain text. |
| `string.endswith(s, suffix)` | Returns true if s ends with suffix. |
| `string.formatint(integer, sep?, group?)` | Inserts the one-character sep into the integer every group digits (defaults: a comma and 3) and returns the text. |
| `string.fromhex(s)` | Converts a hex string, spaces allowed, to the binary string it describes. |
| `string.isalnum(s)` | Returns true if every character of s is alphanumeric. |
| `string.isalpha(s)` | Returns true if every character of s is alphabetic. |
| `string.isascii(s)` | Returns true if every character of s is an ASCII character. |
| `string.islower(s)` | Returns true if every character of s is a lowercase letter. |
| `string.isupper(s)` | Returns true if every character of s is an uppercase letter. |
| `string.iswhitespace(s)` | Returns true if every character of s is whitespace. |
| `string.levenshtein(s1, s2)` | Returns the Levenshtein edit distance between s1 and s2. |
| `string.lstrip(s, chars?)` | Returns s without the characters in chars at its start; chars defaults to whitespace and NUL. |
| `string.partition(s, sep, fromright?)` | Splits s once at the first (or last, if fromright) sep and returns both parts, or nil twice if sep is absent. |
| `string.replace(s, original, substitute, max_replace?)` | Returns s with plain-text original replaced by substitute, at most max_replace times (0 means no limit). |
| `string.rfind(s, pattern, init?, plain?)` | Like string.find, but searches from right to left; returns the start and end indices, or nil. |
| `string.rstrip(s, chars?)` | Returns s without the characters in chars at its end; chars defaults to whitespace and NUL. |
| `string.span(s, start, length?)` | Returns the substring of s that begins at start and is at most length characters long. |
| `string.split(s, separator, limit?)` | Splits s at every occurrence of the plain separator, into at most limit parts. |
| `string.startswith(s, prefix)` | Returns true if s starts with prefix. |
| `string.strip(s, chars?)` | Returns s without the characters in chars at both ends; chars defaults to whitespace and NUL. |
| `string.tohex(s, spaces?, upper?)` | Returns the bytes of s as hex text, separated by spaces if spaces and in capitals if upper. |
| `string.truncate(s, length, ellipsis?)` | Cuts s to at most length characters; if ellipsis and s was cut, its last three characters become dots. |
| `string.uformat(fmt, ...)` | The same as string.format: a server and a game always write numbers with a point. |
| `string.lower(s, index?)` | Returns s in lowercase; with index, only the character at that position (negative counts from the end) is lowered. |
| `string.upper(s, index?)` | Returns s in uppercase; with index, only the character at that position (negative counts from the end) is raised. |

### `table`

| Name | What it does |
|---|---|
| `table.back(t)` | Returns the last element of the array part of t, t[#t]. |
| `table.checkall(t, callback)` | Returns true if callback returns a true value for every value of t. |
| `table.chunk(t, size)` | Returns a new table with the values of t in tables of size values each, the last one perhaps smaller; size must be above zero. |
| `table.clear(t)` | Removes every element from t. |
| `table.clone(t, depth?)` | Returns a copy of t, also copying nested tables down to depth levels (default 100, at least 1). |
| `table.contains(t, value)` | Returns the key of an element of t equal to value, or nil if there is none. |
| `table.countvalues(t)` | Returns a new table that maps each value found in t to the number of times it occurs. |
| `table.create(array_size, hash_size?)` | Returns a new empty table with space preallocated for array_size array and hash_size other elements. |
| `table.dedup(t)` | Sets to nil every key of t whose value already occurred earlier, in place, and returns t. |
| `table.deduped(t)` | Returns a new array with the duplicate values of t removed; t is not changed. |
| `table.deduplicate(t)` | Same as table.dedup. |
| `table.deduplicated(t)` | Same as table.deduped. |
| `table.filter(t, callback, withkey?)` | Sets to nil every key of t for which callback is false or nil, in place, and returns t. |
| `table.filtered(t, callback, withkey?)` | Returns a new table of the entries of t for which callback is true; t is not changed. |
| `table.find(t, callback)` | Returns a value of t for which callback returns true, or nil if there is none. |
| `table.findindex(t, callback)` | Returns the key of the first value of t for which callback returns true, or nil. Same as table.findkey. |
| `table.findkey(t, callback)` | Returns the key of the first value of t for which callback returns true, or nil. |
| `table.foreach(t, callback, withkey?)` | Calls callback for each element of t and stops, returning that result, at the first non-nil result. |
| `table.getn(t)` | Returns the length of the array part of t. |
| `table.invert(t)` | Returns a new table in which every value of t is a key and its key is the value. |
| `table.isarray(t)` | Returns true if t has only the integer keys 1 to n with no holes. |
| `table.keys(t)` | Returns a new array of all keys of t. |
| `table.map(t, callback, withkey?)` | Replaces every value of t with the result of callback, in place, and returns t. |
| `table.mapped(t, callback, withkey?)` | Returns a new table with every value of t replaced by the result of callback; t is not changed. |
| `table.max(t)` | Returns the largest value in t. |
| `table.min(t)` | Returns the smallest value in t. |
| `table.modget(t, index)` | Returns the element of t at index, wrapping around past the end of the array part; t must not be empty. |
| `table.modset(t, index, value)` | Sets the element of t at index to value, wrapping around past the end of the array part; t must not be empty. |
| `table.reduce(t, callback, initial?)` | Folds the values of t with callback, starting from initial (default 0), and returns the result. |
| `table.reorder(t)` | Moves the array part of t into a continuous array without holes, in place, and returns t. |
| `table.reordered(t)` | Returns a new table with the array part of t as a continuous array without holes; t is not changed. |
| `table.reverse(t)` | Reverses the array part of t in place and returns t. |
| `table.reversed(t)` | Returns a new table with the array part of t reversed; t is not changed. |
| `table.size(t, hashonly?)` | Returns how many places the table t has room for, not how many elements it holds; with hashonly, only the hash part's. |
| `table.slice(t, start, end?)` | Returns a new table with the elements of t from start to end (default the length); negatives count from the end, and gaps are closed. |
| `table.sorted(t, comp?)` | Returns a new table with the array part of t sorted; t is not changed. |
| `table.values(t)` | Returns a new array of all values of t. |

### `math`

| Name | What it does |
|---|---|
| `math.atan2(y, x?)` | Same as math.atan; returns the arc tangent of y / x in radians. |
| `math.cbrt(x)` | Returns the cube root of x. |
| `math.clz(n)` | Returns the number of leading zero bits of n. |
| `math.ctz(n)` | Returns the number of trailing zero bits of n. |
| `math.frexp(x)` | Returns m and e such that x = m * 2^e, with the absolute value of m in [0.5, 1) unless x is 0, inf or NaN. |
| `math.hypot(x, y)` | Returns the square root of x squared plus y squared. |
| `math.inf` | Positive infinity; the same value as math.huge. |
| `math.isnan(x)` | Returns true if x is a number and is NaN. |
| `math.ldexp(m, e)` | Returns m * 2^e. |
| `math.popcnt(n)` | Returns the number of set bits of n. |
| `math.rand(m?, n?)` | Same as math.random. |
| `math.round(x)` | Returns x rounded to the nearest integral value, halves away from zero; integer if it fits. |
| `math.sdiv(a, b)` | Returns the signed integer division of a by b, truncated toward zero; b must not be 0. |
| `math.smod(a, b)` | Returns the signed integer remainder of a divided by b, with the sign of a; b must not be 0. |
| `math.trunc(x)` | Returns x with its fractional part removed, toward zero; integer if it fits. |
| `math.udiv(a, b)` | Returns the unsigned integer division of a by b; b must not be 0. |
| `math.umod(a, b)` | Returns the unsigned integer remainder of a divided by b; b must not be 0. |

### `utf8`

| Name | What it does |
|---|---|
| `utf8.from16(s)` | Converts the UTF-16 binary string s to a UTF-8 string. |
| `utf8.to16(s)` | Converts the UTF-8 string s to a UTF-16 binary string. |

### `coroutine`

| Name | What it does |
|---|---|
| `coroutine.xresume(co, ...)` | Resumes co like coroutine.resume, but rethrows its errors and returns only its values, with no leading boolean. |

### `os`

| Name | What it does |
|---|---|
| `os.millis()` | Returns milliseconds on a monotonic clock whose epoch depends on the system. |
| `os.seconds()` | Returns whole seconds on a monotonic clock whose epoch depends on the system. |
| `os.unixseconds()` | Returns the seconds since the UNIX epoch. |
| `os.micros()` | Returns microseconds on a monotonic clock whose epoch depends on the system. |
| `os.nanos()` | Returns nanoseconds on a monotonic clock whose epoch depends on the system. |

<!-- pluto-additions:end -->

## Keywords and compatible mode

Seven words are keywords in Pluto and plain names in Lua: `switch`, `continue`, `enum`, `new`,
`class`, `parent` and `export`.

As a field or a key they are always fine: `t.new`, `{ class = 'compact' }`, `shop:new()`. So is a
`goto` label. A script that declares one as a name of its own (`local class = 'compact'`) runs too, and the
console warns once per word and file:

```text
warning: server.pluto:3: 'class' is a non-portable name [non-portable-name]; rename it, or put compatible_mode 'on' in the manifest
```

In that file the word is then a name, and the syntax that needs it does not work there. A script
that only uses such a global from another file does not compile, and the resource does not start:

```text
server.pluto line 2: this is not valid Pluto: function arguments expected near '<eof>'. 'new' is a keyword of Pluto: rename it, or put compatible_mode 'on' in the manifest to write this resource as plain Lua
```

Rename the variable, or write in the manifest:

```lua
compatible_mode 'on'
script 'server.lua'
```

[`compatible_mode`](ref:manifest/compatible_mode) makes the seven words plain names in every script
of the resource. The rest of Pluto still works, and each keyword is still there with `pluto_` in
front: `pluto_class`, `pluto_new`, `pluto_switch`. Those names work in both modes.

One file can choose for itself with a statement on its first line: `pluto_use class, new` turns
keywords on in a compatible resource, and `pluto_use * = false` turns all seven off in any other.
Write it as a statement: the comment form in Pluto's documentation does nothing in this version.

An in-game function follows the manifest only. The player's game compiles the function alone and
sees neither the file's `pluto_use` nor a keyword the file took as a name, so the server refuses
such a function at start and says so.

## In-game functions

The same language runs in players' games, in the mode the manifest sets. What differs there:

- there is no `os`;
- string patterns count against the instruction limit, so a pattern that would run too long stops
  the function;
- classes, enums and variables of the server script are not there: declare inside the function
  what it uses.

A short function works too:

```lua
-- pluto
local clean = InGameFunction(|ped| -> Native.Ped.CLEAR_PED_BLOOD_DAMAGE(ped))

Player.OnSpawned(function(player)
    clean:Run(player, player)
end)
```

## File names

New resources use `manifest.pluto` and scripts that end in `.pluto`. `manifest.lua` and `.lua`
scripts are read the same way, and a resource may have both kinds of script. The name never
changes how a file is read; only `compatible_mode` does.

GitHub does not know Pluto and shows `.pluto` files without colours. This line in the repository's
`.gitattributes` gives them Lua's:

```text
*.pluto linguist-language=Lua
```

Formatters and linters made for Lua do not read Pluto's own syntax, whatever the file is called.

## Editors

**VS Code** with the ROME VI extension is the supported setup: colours, syntax errors and warnings
from Pluto's own parser, and completion of the API. You do not need Pluto's own VS Code extension
beside it.

**Other editors** can colour `.pluto` files with Pluto's official integrations:

- Sublime Text: the package "Pluto" in Package Control.
- Visual Studio: search the extensions for `calamity-inc.pluto-vsix`.
- IntelliJ and the other JetBrains editors: get the `PlutoLang/Syntax-Highlighting` repository from
  GitHub and add its `Pluto.tmbundle` folder under Settings, Editor, TextMate Bundles. Other
  editors that load TextMate bundles work the same way.

They know nothing of ROME VI's API. Those that run or check a script use a stock Pluto, which has
libraries ROME VI does not.

## The full language reference

[pluto-lang.org](https://pluto-lang.org/) documents the whole language. Its "Runtime Environment"
chapters describe libraries ROME VI does not include: the list at the top of this page is what
counts here.
