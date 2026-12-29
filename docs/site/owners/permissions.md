---
title: Permissions (ACEs)
description: Who may do what on your server, with ACEs and principals, and worked examples.
audience: owners
order: 6
section: Configuration
---

# Permissions (ACEs)

ROME VI decides who may do what with **ACEs** (access control entries) and **principals**.
They live in `permissions.toml`: a table for each principal.

## The four words

- A **principal** is someone or something that can be allowed things: a player, a group, a
  resource.
- An **object** is a thing to allow: a dotted name such as `command.kick` or `vehicle.spawn`.
- An **ACE** allows or denies one principal one object: a name in the `allow` or `deny` list of the
  principal's table.
- A principal can **inherit** from another. The `members` of a principal's table get everything it
  has; `inherits` says the same from the other side.

```toml
[permissions.group.mod]                         # the principal group.mod
members = ["identifier.account:9c41-0b"]        # who belongs to it
allow = ["command.kick"]                        # what it may do
deny = ["command.quit"]                         # what it may not

[permissions.group.admin]
inherits = ["group.mod"]                        # admins have everything mods have
```

A table's name is the principal's. One with a `:` in it is quoted:
`[permissions.identifier."account:9c41-0b"]`.

## Principals

| Principal | Who it is |
| --- | --- |
| `identifier.account:<id>` | A player, by their ROME VI portal account id. The one to use in files |
| `identifier.romevi:<profile>` | A player, by their profile on this server |
| `player.<id>` | A player, by their server id while they are on. Changes each time they join |
| `group.<name>` | A group you make up: `group.mod`, `group.vip` |
| `resource.<name>` | A resource |
| `builtin.everyone` | Everyone |

The two `identifier.` forms are what [`player:GetIdentifiers`](ref:method/Player:GetIdentifiers)
returns, with `identifier.` in front. `players` on the console shows each player's portal
account id.

**The server's owner**, the portal account that holds the license key, is always in
`group.admin`.

## Objects

Objects are dotted names, and an object covers everything below it:

- `command` covers `command.kick`, `command.ban` and every other command.
- `vehicle` covers `vehicle.spawn` and `vehicle.delete`.

Commands use `command.<name>`. Everything else is yours to make up for your resources.

## The rules

1. **Deny wins.** If any ACE a principal has, directly or through its parents, denies an
   object, it is denied, whatever else allows it.
2. **Nothing is allowed by default.** An object no ACE allows is denied.
3. **Commands** are guarded by `command.<name>`. A player may run a command when they are
   allowed it. A command its resource did not restrict runs for anyone, unless an ACE
   denies it.
4. **Admins** start with every command: `group.admin` is allowed `command` on every server. To take
   one from them, `deny` it. In the game, `command` does **not** open the server's own commands that
   change the server or show its addresses, such as `quit`, `set`, `exec`, `add_ace` and `restart`: each needs
   its own permission (`command.restart`) or the [RCON password](rcon.md). A resource that asks whether a
   player is allowed one gets the same answer.
5. **The console** may always run everything.

## Where to write them

Put permissions in `permissions.toml`, which the starter `server.toml` includes. On the console, and
from a resource that is allowed to use them, four commands change them while the server runs:
[`add_ace`](ref:command/add_ace), [`remove_ace`](ref:command/remove_ace),
[`add_principal`](ref:command/add_principal) and [`remove_principal`](ref:command/remove_principal).
`exec permissions.toml` on the console adds what you wrote in the file since the start. **Changes made on the console or by a resource last until the server stops.** To keep
one, write it in `permissions.toml`: the console says what to write.

## Worked examples

### 1. Make someone an admin

Ask them for their portal account id, or find it with `players` while they are on:

```text
romevi › players
2 of 32 slots
    1  Kai                 admin  account 3f2a-77...
    2  Ana                        account 9c41-0b...
```

Then add them in `permissions.toml`:

```toml
[permissions.group.admin]
members = ["identifier.account:9c41-0b..."]
```

To try it before you commit to it, `admin add <account>` on the console makes them an admin
until the next restart.

### 2. Moderators who can kick but not ban

```toml
[permissions.group.mod]
members = [
    # Two moderators.
    "identifier.account:9c41-0b...",
    "identifier.account:5d10-aa...",
    # Admins get everything mods have, and may kick already.
    "group.admin",
]
allow = [
    # Moderators may kick. They may not ban (nothing allows it).
    "command.kick",
]
```

Check it on the console:

```text
romevi › test_ace group.mod command.kick
group.mod is allowed command.kick (as builtin.everyone, group.mod)
romevi › test_ace group.mod command.ban
group.mod is not allowed command.ban: no ACE mentions it (as builtin.everyone, group.mod)
```

### 3. A permission of your own for a resource

Your car-spawning resource should only let VIPs spawn cars. Make up an object, give it to a
group, and have the resource check it.

```toml
[permissions.group.vip]
members = ["identifier.account:9c41-0b..."]
allow = ["vehicle.spawn"]
```

In the resource's `server.lua`:

```lua
Command.Register('car', function(player)
    if not player then return end
    if not player:IsAllowed('vehicle.spawn') then
        return
    end
    local vehicle = Vehicle.Create('airbus', Vector3(-990.0, -2700.0, 20.0))
    print('spawned vehicle ' .. vehicle.Id)
end)
```

[`player:IsAllowed`](ref:method/Player:IsAllowed) answers for a player.
[`Permission.IsAllowed`](ref:function/Permission.IsAllowed) answers for any principal, and
[`Resource.IsAllowed`](ref:function/Resource.IsAllowed) for the resource itself. The developer
guide's [Permissions](../developers/permissions.md) shows how scripts ask.

### 4. Turn a command off for everyone

A resource registered `/tp` without restricting it, so anyone can run it, and you do not want
it used at all. Deny it to everyone:

```toml
[permissions.builtin.everyone]
deny = ["command.tp"]
```

Deny wins, and admins are part of everyone, so nobody can run `/tp` now. The console still
can: it may always run everything.

You cannot use ACEs to hand an unrestricted command to *some* players only: it runs for
anyone unless denied, and a deny cannot be overridden. For that, the command must be
restricted by its resource (the option `restricted = true` of
[`Command.Register`](ref:function/Command.Register)). A restricted command runs only for
principals allowed `command.<name>`, which admins are by default:

```toml
[permissions.group.mod]
allow = ["command.tp"]
```

### 5. The server's own commands from the chat

`/status` and `/restart hud` work from the game's chat for players who are allowed `command.status` and
`command.restart`, once your chat resource may pass lines on to the server's own commands:

```toml
[permissions.resource.chat]
allow = ["console.chat"]
```

Allow [`console.chat`](ref:ace/console.chat) to the one resource that is your chat: what it passes on runs with
the rights of the player it names. `kick`, `ban`, `unban` and `money` work without it. See
[The console from elsewhere](rcon.md#in-the-game).

### 6. Let a resource manage permissions

Some resources add and remove ACEs themselves, for example an admin menu that makes someone
a VIP. A resource runs commands with [`Command.Run`](ref:function/Command.Run) as
`resource.<its name>`, so allow it the four permission commands:

```toml
[permissions.resource.admin-menu]
allow = [
    "command.add_ace",
    "command.remove_ace",
    "command.add_principal",
    "command.remove_principal",
]
```

Without these, the console logs a warning under the `command` topic that names the resource
and the command line, and ends with what to add:

```text
refused: it is not allowed command.add_ace; add "command.add_ace" to allow under [permissions.resource.admin-menu] in permissions.toml
```

### 7. Let a resource stop and start other resources

A resource that runs the server's own commands (`stop`, `kick`, `set`...) needs
`command.<name>` allowed:

```toml
[permissions.resource.admin-menu]
allow = [
    "command.kick",
    "command.restart",
]
```

`command.restart` restarts a resource (`restart shops`), not the server.

### 8. Let a resource restart the server

[`restart_server`](ref:command/restart_server) stops every resource, closes the server and
starts it again at once. Players get no notice and no countdown; their games reconnect by
themselves once it is up. A resource may run it only when you allow it:

```toml
[permissions.resource.admin-menu]
allow = ["command.restart_server"]
```

No resource has it by default, and all of `command` (`allow = ["command"]`) is not enough: name
`command.restart_server` itself. A resource is refused in the first minute
after the server starts, so a faulty script cannot keep it restarting. Without the permission the
console logs:

```text
admin-menu ran Command.Run("restart_server"), refused: it is not allowed command.restart_server; add "command.restart_server" to allow under [permissions.resource.admin-menu] in permissions.toml
```

## How players run commands

ROME VI has **no chat of its own**. A player runs a command through a resource: usually a
chat resource whose page sends what the player typed to its server script, which runs it as
that player with [`player:RunCommand`](ref:method/Player:RunCommand). The player's own ACEs
then decide. A player who may not run a command gets `Command unavailable or not permitted.`
back.

## Looking at what is set

| Console command | Shows |
| --- | --- |
| `list_aces` | Every ACE |
| `list_principals` | Every principal and what it inherits from |
| `test_ace <principal> <object>` | Whether it is allowed, and through which principals |
| `admins` | The owner and the other admins |
