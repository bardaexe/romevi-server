---
title: Moderation
description: Kick, ban and unban players, and give moderators the commands they need.
audience: owners
order: 7
section: Running a server
---

# Moderation

ROME VI has three moderation commands built in: `kick`, `ban` and `unban`. Bans are by
**ROME VI account**, so a banned player cannot come back with a new name.

## The commands

| Console | As a player | What it does |
| --- | --- | --- |
| [`kick <player id> [reason]`](ref:command/kick) | `/kick <player id> [reason]` | Removes the player's current connection. They can join again |
| [`ban <player id> [length] [reason]`](ref:command/ban) | `/ban <player id> [length] [reason]` | Saves a ban on their account, for ever or for a while, removes them, and ends their launcher's hold on your server |
| [`unban <account id>`](ref:command/unban) | `/unban <account id>` | Removes the ban. The ban's answer tells you the account id |

The player id is the number `players` shows on the console:

```text
romevi › players
3 of 32 slots
    1  Kai                 admin  account 3f2a-77...
    2  Ana                        account 9c41-0b...
    3  Spammer                    account 77aa-21...
romevi › kick 3 spamming
romevi › ban 3 spamming again
romevi › ban 2 2h spawning cars on people
```

## Bans that end

A ban lasts for ever unless a length comes right after the player id: whole minutes, hours or
days, such as `30m`, `12h` or `7d`, up to `3650d`. The answer says how long it lasts
(`Player 2 was banned for 2h.`). Once the time is up the ban holds nobody: the player can
join again with nothing more to do. `unban` still lifts it early, and a new `ban` on the same
account replaces the old one, its length too.

Only the first word after the player id can be a length, so `ban 3 cheating 2h` is a ban for
ever with the reason `cheating 2h`. A length outside 1 minute to 3650 days is refused, and
nothing happens.

What a removed player sees in the game:

- kicked with a reason: `You were removed from this server: <reason>` (`kick 3 spamming`
  shows `You were removed from this server: spamming`). The launcher shows it after the game
  closes.
- kicked without one: `You were removed from this server by an administrator.`
- banned: `This account is banned from this server.`

A ban's reason stays in the server's log; the banned player gets the short message only.

## Who may use them

Admins may run these commands, and every command of your resources. In the game, commands that change the
server itself, such as `restart` or `quit`, need [a permission of their own](rcon.md#with-a-permission). The owner of the license is always an admin. Add others in
`permissions.toml` by their portal account id:

```toml
[permissions.group.admin]
members = ["identifier.account:9c41-0b..."]
```

For moderators who should kick but not ban, see
[Permissions, example 2](permissions.md#2-moderators-who-can-kick-but-not-ban).

A few safety rules are built in:

- An admin cannot ban their own account.
- A command is tied to the connection it was aimed at. If the target reconnects before it
  runs, the old command does nothing.
- The console can always reverse a ban.

## Players need a chat resource to use them

ROME VI has no chat of its own, so players cannot type `/kick` until a resource lets them. A
chat resource's page sends what the player typed to its server script, which runs it as that
player with [`player:RunCommand`](ref:method/Player:RunCommand):

```lua
Nui.OnCallback('command', function(player, data)
    player:RunCommand(data.line)
end)

Command.OnReply(function(player, text)
    Nui.Send(player, { reply = text })
end)
```

The player's ACEs decide whether it runs. The server's answer (the result, or that the
command was refused) comes back to the resources through
[`Command.OnReply`](ref:hook/Command.OnReply), for the chat to show. The developer guide's
[Commands](../developers/commands.md) has a full example.

## What a ban keeps and what it does not

- The player's characters, money and inventories on your server are kept. Unbanning brings
  them back as they were.
- A ban lives in your server's own account database (`db/profiles.redb`). It does not reach
  other servers. A ban that ends is kept there with its end; going back to a server version
  from before bans could end makes it a ban for ever.
- Bans are by account only. Bans by device or by IP address are not implemented.
- A player whose [anti-cheat](anti-cheat.md) flag is confirmed is banned the same way only if you
  let flags count and ask for it (`mode = "live"` and `on_confirmed = "ban"` under `[anticheat]`);
  neither is so by default. `unban` lifts that ban like any other, and
  `anticheat clear account:<number>` the flag.
- Moderation does not make a game trustworthy. Anti-cheat detection is not part of this version; the
  telemetry players' games send to the portal is being collected for future anti-cheat work.
