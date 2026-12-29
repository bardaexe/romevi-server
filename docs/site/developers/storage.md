---
title: Storage, files and the database
description: Keep a resource's small values across restarts with Storage, its maps and documents with Files, and its rows in the server's database with Database.
audience: developers
order: 10
section: Scripting
---

# Storage, files and the database

A resource keeps what must outlast a restart on the server, in one of three ways:

- [`Storage`](ref:class/Storage): small values under keys, each resource with its own keys.
- [`Files`](ref:class/Files): the resource's own files, for maps, saved layouts and other
  documents too large for a key.
- [`Database`](ref:class/Database): SQL, for rows, lists that grow, and anything to search.

All three give their result back: there is no callback and nothing to await. `Storage` and `Files`
do so at once. `Database` lets the thread that called wait until the database answered, and the
other threads run meanwhile ([While a call waits](#while-a-call-waits)).

## Small values

```lua
Player.OnJoining(function(player)
    local visits = (Storage.Get('visits') or 0) + 1
    Storage.Set('visits', visits)
    print('Visit number ' .. visits)
end)
```

| Call | Does |
| --- | --- |
| [`Storage.Set(key, value)`](ref:function/Storage.Set) | Saves a value under a key. `nil` removes the key. |
| [`Storage.Get(key)`](ref:function/Storage.Get) | What was saved under a key; nil when nothing is. |

- A **key** is a string of 1 to 128 bytes. Each resource has its own keys: two resources can use
  the same key without meeting.
- A **value** is a string, a number, a boolean or a table, kept as JSON, up to 64 KiB. A list
  stays a list and a table of names stays a table of names; a vector becomes a table with `x`,
  `y` and `z`. An API object, a function, or a table that contains itself cannot be saved, and
  raises.
- `Storage.Get` gives a table back as a new table with the same contents.
- The values are there after the resource or the server restarts.

### A player's data

Keep a player's data under [`player.Account`](ref:property/Player.Account), their portal account
(`account:3f2a-77`): the same on every visit, on every server, and across name changes. Their
name and their server id are not. The values themselves stay on this server: `Storage` is each
server's own, so another server never sees them.

```lua
Player.OnJoining(function(player)
    if not player.Account then return end
    local key = 'seen:' .. player.Account
    print(player.Name .. ' was last here at ' .. tostring(Storage.Get(key)))
    Storage.Set(key, os.time())
end)
```

`player.Account` is nil only on a server that lets players in without the portal.

## Files

A resource can keep its own files on the server: a map made in game, a race track, a layout, a
log. They are kept in the server's data folder (`db/files/<resource>/`), never in the resource's
own folder, so an update of the resource keeps them, and each resource sees only its own.

```lua
local function save(track)
    Files.Write('races/' .. track.name .. '.json', Json.Encode(track))
end

local function load(name)
    local text = Files.Read('races/' .. name .. '.json')
    return text and Json.Decode(text)
end

save({ name = 'airport', laps = 3 })
print(load('airport').laps)
```

| Call | Does |
| --- | --- |
| [`Files.Write(name, text)`](ref:function/Files.Write) | Saves text (any Lua string, bytes too) as a file, replacing what it held. |
| [`Files.Read(name)`](ref:function/Files.Read) | What a file holds; nil when there is no such file. |
| [`Files.Exists(name)`](ref:function/Files.Exists) | Whether a file of this name is kept. |
| [`Files.Delete(name)`](ref:function/Files.Delete) | Removes a file; false when there was none. |
| [`Files.List(folder?)`](ref:function/Files.List) | The files kept, each `{ name, size }`, by name: in a folder and the folders inside it, or all of them. |

```lua
Command.Register('tracks', function()
    for _, file in ipairs(Files.List('races')) do
        print(file.name, file.size .. ' bytes')
    end
end)
```

### Names

- A name is relative, with `/` between folders: `races/airport.json`. It has 1 to 4 parts, each
  1 to 64 of the letters A to Z and a to z, the digits, `.`, `_` and `-`, not starting or ending
  with a dot.
- `..`, a name that starts with `/`, a drive (`C:`), `\` and the names Windows keeps for devices
  (`con`, `nul`, `com1`, `lpt1`, with any extension) are refused, so a name means the same file on
  every server.
- Folders are made by a write and removed when their last file is. `Files.Exists` and
  `Files.Delete` are about files: a folder is neither.
- A name built from a player's text is safe to use: one that would leave the folder raises. Check
  it first when the player should hear why.

### Limits and errors

- A write is whole or not at all: the new text goes to a file beside the old one, which then
  takes its place. A server that stops half way leaves the old file.
- The server's owner sets the limits in `server.toml`, under `[files]`:
  [`files_max_file_mb`](ref:setting/files_max_file_mb) (4 MiB by default, at most 8),
  [`files_max_resource_mb`](ref:setting/files_max_resource_mb) (256 MiB for every file of the
  resource together) and [`files_max_count`](ref:setting/files_max_count) (1000 files). Replacing
  a file counts only its new size.
- A resource's scripts have 16 MiB of memory: read large files one at a time.
- A bad name, a write past a limit or an error of the disk raises, saying why, and changes
  nothing. Lua's `pcall` catches it:

```lua
local ok, why = pcall(Files.Write, 'big.bin', string.rep('x', 5 * 1024 * 1024))
print(ok, why)
```

To read the files a resource ships with (listed under `files` in its manifest), use
[`Resource.LoadFile`](ref:function/Resource.LoadFile); `Files` never reads or changes them.

## SQL

The database is SQLite, shared by every resource: name your tables after your resource
(`bank_accounts`) so they do not meet another's.

```lua
Database.Execute('CREATE TABLE IF NOT EXISTS bank_accounts (account TEXT PRIMARY KEY, balance INTEGER NOT NULL)')

Player.OnJoining(function(player)
    local balance = Database.Scalar('SELECT balance FROM bank_accounts WHERE account = ?', { player.Account })
    print(player.Name .. ' has ' .. (balance or 0))
end)
```

| Call | Runs | Returns |
| --- | --- | --- |
| [`Database.Query(sql, params?)`](ref:function/Database.Query) | A query | Its rows: a list of tables by column name; an empty list when there are none. |
| [`Database.Scalar(sql, params?)`](ref:function/Database.Scalar) | A query | The first column of its first row; nil when there is no row or the value is `NULL`. |
| [`Database.Insert(sql, params?)`](ref:function/Database.Insert) | An `INSERT` | The new row's id. |
| [`Database.Execute(sql, params?)`](ref:function/Database.Execute) | Any other statement: `UPDATE`, `DELETE`, `CREATE TABLE` | How many rows it changed. |
| [`Database.Save(table, row, keys)`](ref:function/Database.Save) | An insert, or an update of the row with the same keys | Nothing. |
| [`Database.CreateTable(name, columns)`](ref:function/Database.CreateTable) | A table for every database | Whether it made one. |
| [`Database.Transaction(statements)`](ref:function/Database.Transaction) | Up to 64 statements, all of them or none | `true`. |

```lua
Database.Execute('CREATE TABLE IF NOT EXISTS shop_sales (id INTEGER PRIMARY KEY, account TEXT, item TEXT)')

Command.Register('buy', function(player)
    if not player then return end
    local id = Database.Insert('INSERT INTO shop_sales (account, item) VALUES (?, ?)', { player.Account, 'water' })
    print('Sale number ' .. id)
end)
```

```lua
Database.Execute('CREATE TABLE IF NOT EXISTS bank_accounts (account TEXT PRIMARY KEY, balance INTEGER NOT NULL)')

Command.Register('richest', function()
    local rows = Database.Query('SELECT account, balance FROM bank_accounts ORDER BY balance DESC LIMIT ?', { 3 })
    for _, row in ipairs(rows) do
        print(row.account, row.balance)
    end
end)
```

### While a call waits

A call to `Database` holds up only its own thread, never the server. So other code of your resource
may run between two calls, and what you read with the first may have changed before the second.

Do not read a number, add to it in Lua and write it back:

```lua
Database.Execute('CREATE TABLE IF NOT EXISTS bank_accounts (account TEXT PRIMARY KEY, balance INTEGER NOT NULL)')

local function spend(player, price)
    -- One statement decides and changes: two purchases at the same time cannot both succeed
    -- with money for one.
    return Database.Execute(
        'UPDATE bank_accounts SET balance = balance - ? WHERE account = ? AND balance >= ?',
        { price, player.Account, price }) == 1
end
```

Steps that belong together go in a [transaction](#transactions).

Some code has to answer before anything else runs. There the call is answered on the spot, and the
resources wait for the database:

- your scripts while they load, so tables made there exist when the next resource starts;
- a handler that may still refuse what happens (`return false`, `Event.Cancel()`), until its first
  wait;
- places where nothing may wait, such as an export another resource calls from such a handler.

Keep statements in those places few and short.

### Tables for every database

A server's owner chooses the database: SQLite, MySQL, MariaDB or PostgreSQL
([Databases and backups](../owners/databases-and-backups.md)).
[`Database.CreateTable(name, columns)`](ref:function/Database.CreateTable) makes a table in whichever
it is, and [`Database.Save(table, row, keys)`](ref:function/Database.Save) saves a row: a new one, or
over the one with the same keys.

```lua
Database.CreateTable('garage_cars', {
    { name = 'id', type = 'id' },
    { name = 'plate', type = 'text', length = 16, notNull = true, unique = true },
    { name = 'account', type = 'text', length = 64, index = true },
    { name = 'fuel', type = 'number', default = 100 },
    { name = 'stored', type = 'boolean', default = true },
    { name = 'bought', type = 'time', default = 'now' },
})

local function saveFuel(plate, account, fuel)
    Database.Save('garage_cars', { plate = plate, account = account, fuel = fuel }, 'plate')
end
```

| Type | Holds |
| --- | --- |
| `id` | A whole number that counts up by itself, the table's key. One a table |
| `integer`, `number` | A whole number, a number with a fraction |
| `text` | Text. With `length`, at most that many characters; a text that is a key, unique or indexed needs one, up to 512 |
| `boolean` | `true` or `false`, which come back as 1 and 0 |
| `time` | A date and time in UTC, `2026-12-31 23:59:59`; the default `'now'` is the time of the row |

`CreateTable` does nothing when there is a table of that name, and gives false. The other keys of a
column are in [`DatabaseColumnOptions`](ref:shape/DatabaseColumnOptions).

### SQL that runs on every database

[`Database.GetType()`](ref:function/Database.GetType) gives `'sqlite'`, `'mysql'` (MariaDB too) or
`'postgres'`, for the few statements that have to differ. Most need not:

- Names in small letters with `_`, without quotes. PostgreSQL makes them small by itself.
- `'text'` in single quotes. Double quotes are for names, in MySQL too.
- `||` joins texts, in MySQL too.
- `LIMIT 10 OFFSET 20`, not `LIMIT 20, 10`.
- `CURRENT_TIMESTAMP` for the time. `datetime('now')`, `NOW()` and `strftime` are of one database each.
- `Database.CreateTable` instead of `INTEGER PRIMARY KEY`, `AUTO_INCREMENT` and `SERIAL`, and
  `Database.Save` instead of `ON CONFLICT`, `ON DUPLICATE KEY` and `INSERT OR REPLACE`.
- `GROUP BY` names every column you select that is not a sum or a count.
- PostgreSQL does not compare a text with a number: give a value of the column's type.

### Values

Values go in through `?` placeholders, one value each, in order, in the `params` list. Never put
a player's text in the SQL itself.

- A value in or out is nil (SQL's `NULL`), a boolean, a number or a string. A boolean is saved as
  1 or 0, and comes back as that number. Blobs are not supported.
- A hole in `params` is `NULL`: `{ 'a', nil, 3 }` gives three values, the highest index counts.
  A key that is not a positive whole number raises.
- A nil at the end is `NULL` too. Lua keeps no nil at the end of a list, so `{ 'a', nil }` holds
  one value; every `?` after the last value gets `NULL`. Values that may be nil can stay in
  their columns' order:

  ```lua
  Database.Execute('CREATE TABLE IF NOT EXISTS shop_notes (account TEXT NOT NULL, note TEXT)')

  local function saveNote(account, note)
      -- When note is nil, the row's note is NULL.
      Database.Insert('INSERT INTO shop_notes (account, note) VALUES (?, ?)', { account, note })
  end

  saveNote('account:3f2a-77', 'paid in cash')
  saveNote('account:3f2a-77')
  ```

  This also means a value you forgot at the end is `NULL`, not an error: declare a column that
  must have a value `NOT NULL`.
- A list from `table.pack(...)` counts its values in `n`, nils at the end included, and the
  statement must have exactly that many `?`s. An `n` below the highest index raises.
- More values than `?`s raise, and so does a statement with `?`s and no `params` at all.
- A column that is `NULL` is nil in its row.

### Tables and columns

A resource that adds a column in a later version checks what its table has before it changes it.
[`Database.HasTable(name)`](ref:function/Database.HasTable) tells whether a table is there, and
[`Database.Columns(table)`](ref:function/Database.Columns) lists its columns in their order, or
gives nil when there is no such table. Each column is a
[`DatabaseColumn`](ref:shape/DatabaseColumn): its `name`, its declared `type` (nil when it
declares none), and whether it is `notNull` and part of the `primaryKey`.

```lua
Database.Execute('CREATE TABLE IF NOT EXISTS bank_accounts (account TEXT PRIMARY KEY, balance INTEGER NOT NULL)')

local function hasColumn(table, name)
    for _, column in ipairs(Database.Columns(table) or {}) do
        if column.name == name then return true end
    end
    return false
end

-- Version 2 keeps when each account was opened.
if not hasColumn('bank_accounts', 'opened') then
    Database.Execute('ALTER TABLE bank_accounts ADD COLUMN opened TEXT')
end
```

Names are matched without regard to case. A view is not a table:
`Database.HasTable` of a view is false. These two read the database's schema for you; a pragma
(`PRAGMA table_info`) stays refused.

### Transactions

Each statement of [`Database.Transaction`](ref:function/Database.Transaction) is a
[`DatabaseStatement`](ref:shape/DatabaseStatement), `{ sql = '...', params = { ... } }`. If one
fails, none of them is kept, and the call raises with the error.

```lua
Database.Execute('CREATE TABLE IF NOT EXISTS bank_accounts (account TEXT PRIMARY KEY, balance INTEGER NOT NULL)')

Command.Register('pay', function(player, args)
    if not player then return end
    Database.Transaction({
        { sql = 'UPDATE bank_accounts SET balance = balance - 50 WHERE account = ?', params = { player.Account } },
        { sql = 'UPDATE bank_accounts SET balance = balance + 50 WHERE account = ?', params = { args[1].Account } },
    })
end, { params = { { name = 'target', type = 'player' } } })
```

### Limits and errors

- SQL is up to 64 KiB.
- A statement has 2 seconds, or what the owner set with `timeout_ms`; one that runs longer is stopped,
  and raises. A transaction's statements share that time. When a statement of MySQL, MariaDB or
  PostgreSQL is stopped or its connection breaks, nobody can say whether it was done.
- Up to 64 threads of a resource wait for the database at once; a call after that is answered on
  the spot.
- A query gives at most 4096 rows; more raises.
- `BEGIN`, `COMMIT`, `SET`, `PRAGMA`, `ATTACH` and whatever else changes the connection are refused:
  resources share the connections. Use `Database.Transaction`. In MySQL and MariaDB, a statement in it
  that makes or changes a table is kept even when a later one fails.
- An SQL error raises, with the database's message. Lua's `pcall` catches it:

```lua
Command.Register('count', function()
    local ok, result = pcall(Database.Scalar, 'SELECT COUNT(*) FROM shop_sales')
    print(ok, result)
end)
```

The examples on this page that write `CREATE TABLE` themselves are for SQLite. A resource you give to
others uses `Database.CreateTable`.
