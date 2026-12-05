# ESX core for Leonida

This is the first **API adaptation**, running standard Lua 5.4 on Leonida's resource host. It is not the upstream FiveM executable or a drop-in replacement for every ESX resource. All money, inventory, jobs and character persistence remain in `dar_core`; no `users`, `user_accounts` or `user_inventory` copies are created. Roleplay must select a server-owned character before an ESX player object exists. Startup on a Story/Co-op server is rejected.

## Startup

Put these resources beside `dar_core`. In the **Roleplay** `server.cfg`:

```cfg
ensure mysql-async
ensure essentialmode
ensure esplugin_mysql
ensure async
ensure es_extended
```

The manifests also declare the dependency graph, so `ensure es_extended` resolves it. Keep the Co-op resource list separate. `dar_jobs` owns paycheck scheduling; this adapter does not add a second paycheck loop.

Import shared objects using the host's supported exports:

```lua
local ESX = exports.es_extended:getSharedObject()
local MySQL = exports['mysql-async']:getSharedObject() -- server only
local Async = exports.async:getSharedObject()
```

Use the returned functions to read current state. Exported table fields such as `xPlayer.money`, `xPlayer.job`, `ESX.Items`, `ESX.Jobs` and `ESX.PlayerData` are snapshots at the time of export; cross-resource metatables and live property mutation are not supported. `xPlayer.getMoney()`, `xPlayer.getJob()` and `ESX.GetPlayerData()` return current state. A wrapper retained after its character leaves refuses access.

## Supported ESX surface

Server shared object:

- `GetPlayers`, `GetPlayerFromId`, `GetPlayerFromIdentifier` return selected characters only.
- `RegisterServerCallback`, `TriggerServerCallback`; network request/reply events `esx:triggerServerCallback` and `esx:serverCallback` retain the legacy argument order. The server binds `source` itself, requires a selected character, replies once and caches the latest 32 request IDs per connection/character to suppress duplicate side effects.
- `RegisterUsableItem`, `UseItem`, `GetItemLabel`, `DoesJobExist`, `SavePlayer`, `SavePlayers`.
- `esx:useItem` validates the configured item and possession before calling the registered server handler. No remote event grants money or inventory.

Player methods:

- Identity/data: `getIdentifier`, `getName`, `getData`, `getGroup` (`admin`/`user` from the server admin configuration).
- Money: `getMoney`, `setMoney`, `addMoney`, `removeMoney`, `getAccount`, `getAccounts`, `setAccountMoney`, `addAccountMoney`, `removeAccountMoney`. Integer amounts must pass `dar_core`'s caps and insufficient-funds checks. Accounts are `cash` and `bank`; `money` aliases `cash`. Unsupported accounts such as `black_money` return nil/false; they never map to ordinary cash.
- Inventory: `getInventory`, `getInventoryItem`, `getWeight`, `getMaxWeight`, `canCarryItem`, `addInventoryItem`, `removeInventoryItem`, `setInventoryItem`. Configured items and weight capacity apply. Legacy `limit` is `-1` because this host uses weight capacity; scripts must check mutation results or `canCarryItem`.
- Job/duty: `getJob`, `setJob`, `setDuty`. Jobs/grades must exist in the authoritative configuration. Job getters include label, grade label and grade salary.
- Coordinates/events: `getCoords`, `setCoords`, `triggerEvent`. Teleports use the existing server-validated host path. These methods do not implement GTA/FiveM vector userdata.

Client shared object:

- `GetPlayerData`, `IsPlayerLoaded`, `TriggerServerCallback`.
- Consumes server `dar:playerData` and `dar:characterRequired`; emits local `esx:playerLoaded` once, then `esx:playerData`, changed `esx:setJob`, `esx:setAccountMoney`, and logout `esx:onPlayerLogout`.
- Cached initial server data may contain catalog labels/weights; subsequent raw `dar:playerData` inventory rows contain name/count and a name fallback for label. Use server callbacks when full authoritative catalog metadata is required.
- Callback IDs are bounded, pending calls are capped at 32 and time out after 15 seconds.

## Dependency adapters

**mysql-async** exposes `Sync`/`Async` execute, fetchAll, fetchScalar, insert, store and transaction, plus `ready`. It also exports the conventional `mysql_execute`, `mysql_fetch_all`, `mysql_fetch_scalar`, `mysql_insert`, `mysql_store`, `mysql_transaction` and `is_ready` functions. Async work is deferred to the Lua host's next scheduler tick; SQLite work is synchronous within that tick and subject to the host query limits. It is not an external MySQL connection pool. `getBackend()` returns `sqlite`.

Named `@name` parameters are converted to positional bound parameters outside SQL strings/comments; values are never interpolated into SQL. Repeated names bind repeatedly. Plain `?` positional parameters are supported; mixed/numeric parameters and missing values fail. Transactions are atomic and return false on SQL failure. The dialect is SQLite: MySQL migrations, connection strings, JSON/geometry types, MariaDB functions and `INSERT ... SET` need deliberate porting. No upstream schema is automatically imported.

**essentialmode** exports a small bridge: `getSharedObject()` with `GetPlayerFromId`, `GetPlayers`, `GetPlayerFromIdentifier`, `GetGroup`, plus direct `getPlayerFromId`/`getPlayers` exports. It delegates to existing selected characters and server permissions. It does not create a second login flow, money cache, groups DB or GTA player wrapper.

**esplugin_mysql** exports `getPlayerData(id)` and `savePlayer(id)` over the same `dar_core` record, and `getBackend()` returns `dar_core/sqlite`. Legacy EssentialMode database hooks/schema are not implemented. This original bridge includes no upstream unlicensed implementation.

**async** exports `parallel`, `parallelLimit`, `series`. Lists are capped at 256 tasks; concurrency is 1–32. Each task receives `done(result)`; results retain input order, duplicate completions are ignored, and the final callback runs once (including an empty list). Tasks may schedule callbacks, but cannot yield across an exported function boundary. A thrown task error fails the operation; no success completion is fabricated.

## Deliberately unavailable

- `TriggerEvent('esx:getSharedObject', callback)` and EssentialMode's callback-carrying events: this host serializes event values to JSON. Functions must cross resources through exports.
- `@mysql-async/lib/MySQL.lua`, `@async/async.lua` and other cross-resource script includes; import exports instead.
- ESX native menus/NUI, notifications, marker loops, GTA V weapon/pickup/loadout operations, skinchanger, housing door natives, vehicles and police tasks. The game adapter must implement and verify those independently; no no-op success stubs are provided here.
- MySQL network service/connection strings, upstream SQL installation, complete EssentialMode group/permission/command APIs, direct writes to the ESX snapshots, and arbitrary extra accounts.
- Hot-restarting a provider invalidates existing callable proxies; dependent scripts must restart/reacquire exports. Host dependency guards prevent stopping a provider while a dependent resource remains running.

## Source provenance and license

The compatibility implementations are original Leonida code under GPL-3.0-or-later, following the API names/call shapes of the sources below. No upstream implementation bodies, binaries, assets or SQL migrations are bundled. The ESX project attribution is retained here; the included `LICENSE` is the GPL text from the pinned ESX repository.

- ESX reference: [mitlight/es_extended, f3e55a9f4164020a982cdab9fb7aaf4ca4f2ae4f](https://github.com/mitlight/es_extended/tree/f3e55a9f4164020a982cdab9fb7aaf4ca4f2ae4f), GPL-3.0-or-later, copyright 2015–2018 Jérémie N'gadi. APIs inspected in `server/functions.lua`, `server/classes/player.lua` and `server/main.lua`.
- MySQL API reference: [brouznouf/fivem-mysql-async, c5fa317a65acfe2eef453257e19e3b4fde137089](https://github.com/brouznouf/fivem-mysql-async/tree/c5fa317a65acfe2eef453257e19e3b4fde137089), MIT; `lib/MySQL.lua` inspected. Its C#/JS MySQL implementation is not bundled.
- EssentialMode reference: [kanersps/essentialmode, 5acf5a8d00f0beae91d8f2337c5377bbe951ca5a](https://github.com/kanersps/essentialmode/tree/5acf5a8d00f0beae91d8f2337c5377bbe951ca5a), AGPL-3.0. No EssentialMode implementation is copied into these bridges.
- Plugin reference: [kanersps/esplugin_mysql, 6265c599adf48a126bd2a58253bc1655c2f7c59e](https://github.com/kanersps/esplugin_mysql/tree/6265c599adf48a126bd2a58253bc1655c2f7c59e). Repository contains no license file at this revision; only its README dependency contract was used, and no source was copied.
- The requested [ESX-Org/async](https://github.com/ESX-Org/async) returned HTTP 404 on 2026-12-05. No revision or license is inferred. The three original combinators implement the callback usage visible in the pinned ESX source.

Running this adapter does not certify third-party ESX resources as compatible. Port and test each resource's SQL, imports, callbacks and native calls before enabling it.
