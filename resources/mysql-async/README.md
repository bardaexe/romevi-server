# Leonida mysql-async API adapter

Original GPL-3.0-or-later compatibility code. Storage is **SQLite**, provided by the Leonida host; no MySQL server, connection pool or upstream code is bundled.

```lua
local MySQL = exports['mysql-async']:getSharedObject()
MySQL.Async.fetchScalar('SELECT balance FROM example WHERE id=@id', {id=1}, function(value)
    -- Handle the result on a later scheduler tick.
end)
```

See `../es_extended/COMPATIBILITY.md` for supported methods, query limits, named-parameter rules, dependency ordering and pinned upstream provenance. Cross-resource `@...` script imports are unavailable. MySQL SQL dialect migrations need porting to SQLite.
