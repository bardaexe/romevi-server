---
title: Money
description: Cash and bank, kept by each server for every portal account. Reading and changing them, moving money between them, accounts that are not online, and the two money hooks.
audience: developers
order: 17
section: The shared world
---

# Money

Every player has two balances on your server: **cash** and a **bank** balance. The server keeps
them, not the player's game and not a resource: per portal account, in the server's own
database, across visits and restarts. Your resources read and change them with methods of
[`Player`](ref:class/Player), and hear every change with a hook.

- Each balance is a whole number of dollars from **0 to 2,147,483,647**.
- A change that would pass that is **refused with `limit`, and nothing changes**. The server
  never cuts a balance down to fit.
- A change that takes more than there is is **refused with `not-enough`, and nothing is taken**.
- The money belongs to the player's portal account ([`player.Account`](ref:property/Player.Account)),
  on this server only. It is the same whichever routing bucket they are in.
- A player the server sees for the first time starts with what the owner set in `server.toml`:
  `start_cash` and `start_bank` under `[money]` (both 0 unless set).

## In the player's game

The player's game shows the server's money as its own. When a player joins, when they are back
in the world after dying, and whenever their balance changes, the server's cash is written into
the game's wallet and the server's bank into the game's bank, so the HUD and the shops see the
amounts your server keeps. When the game changes its own money (a pickup, a shop, a robbery), it
reports the change to the server, which treats it as a
[change the game made](#refusing-what-the-game-does): your resources may refuse it, and then the
game gets the server's balances back.

**The game's own cash machines serve nobody yet.** They stand on the map, but the game turns every
player away with "You need a bank account to use ATMs", whatever the server's bank holds. Until that
changes, let players move their money in a page of your own: with `atms = false` under `[places]`,
put it at the machines yourself ([Pages in the world](world-pages.md#at-one-of-the-maps-own-props)).
What this page says about transfers at a cash machine counts once the game serves players there.

- **The game's bank is set the game's own way.** When the game's bank holds less than the
  server's, the difference is paid in through the game's own bank transaction; when it holds
  more, the difference is taken out through the game's own removal, from the bank's first few
  stacks of money at a time, so a large difference can take a few rounds. The game never has
  its bank written by hand: that would make it refuse its own bank transactions until the game
  is loaded again.
- **The game books cash a moment later too** when the player's wallet was empty: it is waited for in
  the same way, and never reported as money the game handed out.
- **The game books its bank a moment later.** A write the game has not shown yet is waited for
  for up to 3 seconds, and nothing is reported while it lands. A change to the game's bank in
  that wait is not reported (a change to its cash is, once the wait is over); the server's
  balances count, and are written again with the next change.
- **The game's bank has room for only so much.** The game lets its bank hold more as its own
  story goes on, so a player's game may take only part of the server's bank, or none of it. The
  game then shows less than the server keeps; nothing is reported for that, and the server's
  balance stays whole.
- The game's bank is counted over all of its stacks of money, as its HUD, its cash machines and
  its bank app show it.
- The game shows at most **$999,999,999** in its wallet and in its bank. A larger balance is still kept in full
  on the server.
- The game reports a change once its money has stopped moving for a moment, so cash and bank
  booked a moment apart at a cash machine arrive together, as one `'transfer'`.
- What happens to the game's money while the player is dead or loading is not reported. The
  server's balances are written back when they are in the world again.
- A new body the server gives the player (a skin from
  [`player:SetSkin`](ref:method/Player:SetSkin), its removal with
  [`player:ClearSkin`](ref:method/Player:ClearSkin), a spawn) may come with a wallet of its
  own. For a second after it nothing is reported, so the new body's empty wallet is no spend;
  then the server's balances are written into it.
- A player without a portal account has no money on the server: their game keeps its own, and
  nothing is reported.

## Reading and changing

| Method | Returns | What it does |
| --- | --- | --- |
| [`player:GetCash()`](ref:method/Player:GetCash) | `integer` | The cash they carry. |
| [`player:SetCash(amount)`](ref:method/Player:SetCash) | `boolean, reason?` | Sets it. |
| [`player:AddCash(amount)`](ref:method/Player:AddCash) | `boolean, reason?` | Gives cash. |
| [`player:RemoveCash(amount)`](ref:method/Player:RemoveCash) | `boolean, reason?` | Takes cash. |
| [`player:GetBank()`](ref:method/Player:GetBank) | `integer` | Their bank balance. |
| [`player:SetBank(amount)`](ref:method/Player:SetBank) | `boolean, reason?` | Sets it. |
| [`player:AddBank(amount)`](ref:method/Player:AddBank) | `boolean, reason?` | Pays into the bank account. |
| [`player:RemoveBank(amount)`](ref:method/Player:RemoveBank) | `boolean, reason?` | Takes from the bank account. |
| [`player:Deposit(amount)`](ref:method/Player:Deposit) | `boolean, reason?` | Moves cash into the bank. |
| [`player:Withdraw(amount)`](ref:method/Player:Withdraw) | `boolean, reason?` | Moves money from the bank to cash. |

Every change returns `true`, or `false` and one of these reasons:

| Reason | When |
| --- | --- |
| [`'invalid'`](ref:reason/invalid) | The amount is negative or not a whole number (`2.0` counts as whole). |
| [`'limit'`](ref:reason/limit) | A balance would pass 2,147,483,647. |
| [`'not-enough'`](ref:reason/not-enough) | They have less than it takes. |
| [`'gone'`](ref:reason/gone) | The player left. |
| [`'no-account'`](ref:reason/no-account) | The player joined without a portal account, so the server keeps no money for them. A server that requires the portal has no such players. |

An amount that is not a number at all (`player:AddCash('lots')`) is a mistake in the script and
raises an error, as everywhere in the API. `GetCash` and `GetBank` give 0 for a player who left
or has no portal account.

```lua
Command.Register('pay', function(player)
    if not player then return end
    local ok, reason = player:AddCash(100)
    if not ok then
        print('Not paid:', reason)
    end
end)
```

### A deposit is one change

[`player:Deposit(amount)`](ref:method/Player:Deposit) and
[`player:Withdraw(amount)`](ref:method/Player:Withdraw) move both balances together, or
neither: there is no moment when the money is out of one and not yet in the other, also if the
server stops in between. The limit counts on the side that receives: a deposit that would take
the bank past 2,147,483,647 is refused with `limit`, and the cash stays.

```lua
Command.Register('bankall', function(player)
    if not player then return end
    local ok, reason = player:Deposit(player:GetCash())
    print(ok and 'All cash is in the bank' or ('Not deposited: ' .. reason))
end)
```

## Examples

### A salary on a timer

```lua
Timer.Every(600000, function()
    for _, player in ipairs(Player.All()) do
        player:AddBank(500)
    end
end)
```

### A paid command

```lua
Command.Register('heal', function(player)
    if not player then return end
    local ok, reason = player:RemoveCash(200)
    if not ok then
        print(player.Name, 'cannot pay for healing:', reason)
        return
    end
    player:SetHealth(200)
end)
```

When the player has less than $200, `RemoveCash` takes nothing and gives `false, 'not-enough'`,
so the command stops before healing.

### A transfer between players

```lua
Command.Register('give', function(player, args)
    if not player then return end
    local target, amount = Player.Get(args[1]), args[2]
    if not target then return end
    local ok, reason = player:RemoveCash(amount)
    if not ok then
        print('Not given:', reason)
        return
    end
    if not target:AddCash(amount) then
        player:AddCash(amount)
    end
end, { params = { { name = 'id', type = 'integer' }, { name = 'amount', type = 'integer' } } })
```

The money is taken first; when the other player cannot take it (they left, or their cash is at
the limit), it goes back.

## Accounts that are not online

A player who is not on the server still has their money.
[`Player.GetMoney(account)`](ref:function/Player.GetMoney) reads it and
[`Player.SetMoney(account, cash, bank)`](ref:function/Player.SetMoney) sets both at once, by
the portal account as [`player.Account`](ref:property/Player.Account) gives it (with or without
`account:`).

| Function | Returns | What it does |
| --- | --- | --- |
| [`Player.GetMoney(account)`](ref:function/Player.GetMoney) | `{ cash, bank }?` | Both balances; nil when the server never saw this account. |
| [`Player.SetMoney(account, cash, bank)`](ref:function/Player.SetMoney) | `boolean, reason?` | Sets both. `invalid`, `limit`. An account the server never saw is kept from then on. |

```lua
Command.Register('richest', function(_, args)
    local money = Player.GetMoney(args[1])
    if not money then
        print('That account never played here')
        return
    end
    print('Cash', money.cash, 'Bank', money.bank)
end, { params = { { name = 'account', type = 'string' } }, restricted = true })
```

Both work for an account that is online too; then its player hears the change as with the
methods.

## Hearing changes

[`Player.OnMoneyChanged`](ref:hook/Player.OnMoneyChanged) runs for each balance that changed,
whoever changed it: a resource, the console's `money` command, or the player's game. A deposit
is heard twice: once for the cash, once for the bank.

```lua
Player.OnMoneyChanged(function(player, change)
    print(player.Name, change.account, change.old, '->', change.new, change.cause)
end)
```

`change` has four fields:

| Field | Meaning |
| --- | --- |
| `account` | `'cash'` or `'bank'`. |
| `old`, `new` | The balance before and after. |
| `cause` | Why: `'script'` (a resource), `'console'` (the console's `money`), and from the player's game `'transfer'` (an ATM or the bank app), `'gain'` (money the game handed out: loot, a sale) or `'spend'` (money the game took: a fee, a bet, a purchase in a shop, the game's own Repair at a gas station ([Repair at the game's gas stations](vehicles.md#repair-at-the-games-gas-stations)); refusing that one gives the money back, but the car stays repaired). `'purchase'` is a price the server set itself: a fill-up at a gas station ([Fuel](vehicles.md#fuel)). Refused, the tank is not filled either. |

The hook runs shortly after the change, never in the middle of the call that made it: a
handler that changes money again does not run inside your own `AddCash`.

## Refusing what the game does

[`Player.OnMoneyChanging`](ref:hook/Player.OnMoneyChanging) is a hook that asks. It is asked
only for a change the player's game makes by itself: a transfer at an ATM, money the game hands
out, money it takes. A handler that returns `false` refuses it, and the server's balances stay
as they were. Your resources' own changes and the console's are never asked.

```lua
Player.OnMoneyChanging(function(player, change)
    if change.cause == 'gain' and change.new - change.old > 10000 then
        return false
    end
end)
```

Refused, the server's balances stay as they were, and the player's game is given them back: the
cash it handed out leaves the wallet again.

For cash from one of the game's own street events, `change.event` is the
[`WorldEvent`](world-events.md) it is from. The server has cut it to the owner's limit by then.

A transfer asks once for each balance it moves; refusing either refuses both. As with every hook
that asks, the answer is what the handler returns before it first waits.

With `set money_enabled off` nothing is asked: every change the game makes is refused (see
[Running your own money](#running-your-own-money)). Otherwise the owner says with
[`money_from_game`](ref:setting/money_from_game) what a `'gain'` needs:

| `money_from_game` | A `'gain'` counts |
| --- | --- |
| `on` | unless a handler refuses it |
| `log` (the default) | the same, and the server's log says when no handler agreed to it |
| `spend` | only when a handler agrees, by returning `true` |
| `off` | never; no handler is asked |

Transfers and spends count in every case, unless a handler refuses them. A resource that wants
some of the game's own money to count returns `true` for it, so it works whatever the owner set:

```lua
Player.OnMoneyChanging(function(player, change)
    if change.cause == 'gain' and change.new - change.old <= 200 then
        return true
    end
end)
```

### While a page has the machine

A resource can put its own page on the glass of the game's cash machines while players use them
(see "A screen the player uses" in [Pages in the world](world-pages.md)). While a player's
screen shows such a page, the game's own menu still runs under it, unseen: so every transfer the
player's game makes by itself in that time is refused at once, without asking
`Player.OnMoneyChanging`, and the game is given the server's balances back. Gains and spends are
asked as always, and other players' transfers too. When the visit ends, the player's transfers are
asked again. The page moves money with the server's methods instead:
[`player:Deposit`](ref:method/Player:Deposit) and `player:Withdraw`, called from the page's
`Nui.call` handlers on the server.

This keeps a hidden menu from moving money by accident; it is no rule of your bank. Whether a page
is up is the word of the player's game, and a transfer it makes without one is asked like any
other. A bank with rules of its own, such as fees or limits, refuses every transfer of the game:

```lua
Player.OnMoneyChanging(function(player, change)
    if change.cause == 'transfer' then return false end
end)
```

## Running your own money

A server whose resources keep money their own way (per character, in several currencies, shown
in their own page) turns the server's money off in `server.toml`:

```toml
[places]
banks = false
atms = false

[money]
enabled = false
```

While it is off:

- Every method that changes money (`SetCash`, `AddCash`, `RemoveCash`, `SetBank`, `AddBank`,
  `RemoveBank`, `Deposit`, `Withdraw`, [`Player.SetMoney`](ref:function/Player.SetMoney))
  answers `false, 'unsupported'`. [`player:GetCash()`](ref:method/Player:GetCash) and
  `player:GetBank()` give 0, and [`Player.GetMoney`](ref:function/Player.GetMoney) nil.
- `Player.OnMoneyChanged` and `Player.OnMoneyChanging` are never heard.
- A player who joins for the first time gets no start amounts. The balances the server already
  keeps stay in its database untouched, and are back when the owner turns it on again.
- The game's cash and bank leave every player's HUD: the game system `money_hud` is off whatever
  the owner or [`player:SetGameSystem`](ref:method/Player:SetGameSystem) set. The places the
  owner leaves on (banks, cash machines, shops) still run the game's own money, which is why the
  example turns `banks` and `atms` off with it.
- The console's `money` answers "Money is off on this server (set money_enabled on)."

A resource that runs its own bank can still use the game's cash machines as its own: with
`atms = false` under `[places]`, it finds them with `MapProp.FindNear` and puts its page there
([Pages in the world](world-pages.md#at-one-of-the-maps-own-props)).

A resource reads the switch with
[`Server.GetSetting('money_enabled', true)`](ref:function/Server.GetSetting) and keeps its own
money with [`Storage`](ref:class/Storage), [`Database`](ref:class/Database) or
[`player:SetData`](ref:method/Player:SetData). This one keeps a wallet for each of a player's
characters:

```lua
local function wallet(player, character)
    return 'wallet:' .. player.Account .. ':' .. character
end

local chosen = {}

Command.Register('character', function(player, args)
    if not player or not player.Account then return end
    local character = math.tointeger(tonumber(args[1]))
    if not character or character < 1 or character > 3 then
        print('Choose a character from 1 to 3')
        return
    end
    chosen[player.Id] = character
    print(player.Name .. ' has ' .. (Storage.Get(wallet(player, character)) or 0) .. ' coins')
end)

Command.Register('earn', function(player)
    local character = player and chosen[player.Id]
    if not character then return end
    local key = wallet(player, character)
    Storage.Set(key, (Storage.Get(key) or 0) + 10)
end)

if Server.GetSetting('money_enabled', true) then
    print('The server keeps money too: turn it off with set money_enabled off')
end
```

## On the console

The owner reads and changes a player's money on the server's console:

```text
romevi › money 3
✓ Kai · #3: cash $1,500 · bank $20,000
romevi › money 3 cash add 500
✓ Kai · #3: cash $2,000 (was $1,500)
```

`money <player> cash|bank set|add|remove <amount>` changes one balance, with the same limits as
the methods. A change on the console is heard as cause `'console'`. A player may run it too
when an ACE allows them `command.money`, and a resource with
[`Command.Run`](ref:function/Command.Run) when it is allowed `command.money`. With `set money_enabled off`
it changes nothing and says so.

## What the server keeps

The balances are in the server's `db/world.sqlite`, one row per portal account. Every change
counts at once and is written to the file right behind it, so nobody waits for the disk
([what a crash can lose](../owners/index.md#when-the-disk-is-slow)). The database itself refuses a
balance below 0 or above 2,147,483,647. Keep this file when moving the server: it holds everyone's money.
