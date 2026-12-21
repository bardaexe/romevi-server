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
| [`ban <player id> [reason]`](ref:command/ban) | `/ban <player id> [reason]` | Saves a ban on their account, removes them, and ends their launcher's hold on your server |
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
```

What a removed player sees in the game:

- kicked with a reason: `You were removed from this server: <reason>` (`kick 3 spamming`
  shows `You were removed from this server: spamming`). The launcher shows it after the game
  closes.
- kicked without one: `You were removed from this server by an administrator.`
- banned: `This account is banned from this server.`

A ban's reason stays in the server's log; the banned player gets the short message only.

## Who may use them

Admins may run every command. The owner of the license is always an admin. Add others in
`permissions.cfg` by their portal account id:

```cfg
add_principal identifier.account:9c41-0b... group.admin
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
  other servers.
- Bans are by account only. Bans by device or by IP address are not implemented.
- Moderation does not make a game trustworthy. There is no anti-cheat in ROME VI yet; the
  telemetry players' games send to the portal is being collected for future anti-cheat work.
