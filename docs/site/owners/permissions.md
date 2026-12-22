---
title: Permissions (ACEs)
description: Who may do what on your server, with ACEs and principals, and worked examples.
audience: owners
order: 6
section: Configuration
---

# Permissions (ACEs)

ROME VI decides who may do what with **ACEs** (access control entries) and **principals**.
They live in `permissions.cfg`, one line each.

## The four words

- A **principal** is someone or something that can be allowed things: a player, a group, a
  resource.
- An **object** is a thing to allow: a dotted name such as `command.kick` or `vehicle.spawn`.
- An **ACE** allows or denies one principal one object:
  `add_ace group.mod command.kick allow`.
- A principal can **inherit** from another: `add_principal group.admin group.mod` gives
  admins everything mods have.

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
4. **Admins** start with every command: every server begins with
   `add_ace group.admin command allow` already in place.
5. **The console** may always run everything.

## Where the lines go

Put permissions in `permissions.cfg`, which `server.cfg` runs with `exec permissions.cfg`.
The same four commands also work on the console, and from a resource that is allowed to use
them. **Changes made on the console or by a resource last until the server stops.** To keep
one, put it in `permissions.cfg`.

## Worked examples

### 1. Make someone an admin

Ask them for their portal account id, or find it with `players` while they are on:

```text
romevi › players
2 of 32 slots
    1  Kai                 admin  account 3f2a-77...
    2  Ana                        account 9c41-0b...
```

Then add them in `permissions.cfg`:

```cfg
add_principal identifier.account:9c41-0b... group.admin
```

To try it before you commit to it, `admin add <account>` on the console makes them an admin
until the next restart.

### 2. Moderators who can kick but not ban

```cfg
# Two moderators.
add_principal identifier.account:9c41-0b... group.mod
add_principal identifier.account:5d10-aa... group.mod

# Moderators may kick. They may not ban (nothing allows it).
add_ace group.mod command.kick allow

# Admins get everything mods have, and already have every command.
add_principal group.admin group.mod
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

```cfg
add_principal identifier.account:9c41-0b... group.vip
add_ace group.vip vehicle.spawn allow
```

In the resource's `server.pluto`:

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

```cfg
add_ace builtin.everyone command.tp deny
```

Deny wins, and admins are part of everyone, so nobody can run `/tp` now. The console still
can: it may always run everything.

You cannot use ACEs to hand an unrestricted command to *some* players only: it runs for
anyone unless denied, and a deny cannot be overridden. For that, the command must be
restricted by its resource (the option `restricted = true` of
[`Command.Register`](ref:function/Command.Register)). A restricted command runs only for
principals allowed `command.<name>`, which admins are by default:

```cfg
add_ace group.mod command.tp allow
```

### 5. Let a resource manage permissions

Some resources add and remove ACEs themselves, for example an admin menu that makes someone
a VIP. A resource runs commands with [`Command.Run`](ref:function/Command.Run) as
`resource.<its name>`, so allow it the four permission commands:

```cfg
add_ace resource.admin-menu command.add_ace allow
add_ace resource.admin-menu command.remove_ace allow
add_ace resource.admin-menu command.add_principal allow
add_ace resource.admin-menu command.remove_principal allow
```

Without these, the console logs a warning under the `command` topic that names the resource
and the command line, and ends with the line to add:

```text
refused: it is not allowed command.add_ace; server.cfg needs `add_ace resource.admin-menu command.add_ace allow`
```

### 6. Let a resource stop and start other resources

A resource that runs the server's own commands (`stop`, `kick`, `set`...) needs
`command.<name>` allowed:

```cfg
add_ace resource.admin-menu command.kick allow
add_ace resource.admin-menu command.restart allow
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
