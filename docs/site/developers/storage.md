---
title: Storage and the database
description: Keep a resource's small values across restarts with Storage, and its rows in the server's SQLite database with Database.
audience: developers
order: 10
section: Scripting
---

# Storage and the database

A resource keeps what must outlast a restart in the server's own database, in one of two ways:

- [`Storage`](ref:class/Storage): small values under keys, each resource with its own keys.
- [`Database`](ref:class/Database): SQL, for rows, lists that grow, and anything to search.

Both return at once, with their result: there is no callback and nothing to await.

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

Names are matched as SQLite matches them, without regard to case. A view is not a table:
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
- A statement has 100 ms; one that runs longer is stopped, and raises. A transaction's statements
  share one 100 ms.
- A query gives at most 4096 rows; more raises.
- Attaching another database, pragmas and loading extensions are refused.
- An SQL error raises, with SQLite's message. Lua's `pcall` catches it:

```lua
Command.Register('count', function()
    local ok, result = pcall(Database.Scalar, 'SELECT COUNT(*) FROM shop_sales')
    print(ok, result)
end)
```

It is SQLite: write `INTEGER PRIMARY KEY` for an id that counts up, `ON CONFLICT ... DO UPDATE`
to insert or update, and `CURRENT_TIMESTAMP` for the time.
