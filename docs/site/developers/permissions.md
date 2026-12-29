---
title: Permissions
description: Ask the server's ACE lists from a script whether a player, a group or the resource itself is allowed something.
audience: developers
order: 9
section: Scripting
---

# Permissions

Who may do what on a server is written by its owner, in the server's **ACE lists**. A script asks
them, and changes them only with the owner's leave (see
[Changing permissions while the server runs](#changing-permissions-while-the-server-runs)).

## The words

- An **object** is a thing to allow: a dotted name such as `command.kick` or `vehicle.spawn`. An
  object covers everything below it: `command` covers `command.kick`.
- A **principal** is someone or something that can be allowed objects: a player, a group, a
  resource.
- An **ACE** allows or denies one principal one object. A principal can inherit from another,
  as a player joins a group.
- **Deny wins**: if any ACE a principal has, directly or through what it inherits, denies an
  object, it is denied. An object no ACE allows is denied.

Commands use the objects `command.<name>` (see [Commands](commands.md)). Every other object is
yours to make up for your resource: name it after the resource (`shop.discount`).

## Asking

| Call | Asks for |
| --- | --- |
| [`player:IsAllowed(object)`](ref:method/Player:IsAllowed) | A player: whether they are allowed the object. False once they left. |
| [`player:IsAdmin()`](ref:method/Player:IsAdmin) | A player: whether they are in `group.admin`. |
| [`arrival:IsAllowed(object)`](ref:method/Arrival:IsAllowed), [`arrival:IsAdmin()`](ref:method/Arrival:IsAdmin) | Someone still connecting, by their identifiers (they have no player id yet). |
| [`Permission.IsAllowed(principal, object)`](ref:function/Permission.IsAllowed) | Any principal, by its name. |
| [`Resource.IsAllowed(object)`](ref:function/Resource.IsAllowed) | This resource, the principal `resource.<name>`. |

Each returns a boolean, at once.

`command` covers every command of your resources, but not the server's own commands that change
it: `player:IsAllowed('command.quit')` is true only when the owner allowed `command.quit` by its
name, as when the player types `/quit`. The same goes for `arrival:IsAllowed`, and for
`Permission.IsAllowed` of any principal but a resource's. Ask for the command you are about to run,
never for `command` in its place: a resource's own rights often reach further than the player's.

```lua
Command.Register('car', function(player)
    if not player then return end
    if not player:IsAllowed('vehicle.spawn') then
        print(player.Name .. ' may not spawn cars')
        return
    end
    Vehicle.Create('airbus', Vector3(-990.0, -2700.0, 20.0))
end)
```

The owner gives the object to whom they choose, in `permissions.toml`:

```toml
[permissions.group.vip]
members = ["identifier.account:3f2a-77"]
allow = ["vehicle.spawn"]
```

```lua
Player.OnJoining(function(player)
    if player:IsAdmin() then
        print(player.Name .. ' is an admin')
    end
end)
```

```lua
Command.Register('canmodskick', function()
    print(Permission.IsAllowed('group.mod', 'command.kick'))
end)
```

```lua
Command.Register('restartshops', function()
    if not Resource.IsAllowed('command.restart') then
        print('The owner must allow resource.' .. Resource.Name .. ' command.restart')
        return
    end
    Command.Run('restart shops')
end, { restricted = true })
```

`restart shops` restarts the resource `shops`, not the server. A resource that restarts the
whole server runs [`restart_server`](ref:command/restart_server), and the owner allows it
`command.restart_server`: one more object, as above. See
[Restarting the server](commands.md#restarting-the-server).

## Principals

| Principal | Who it is |
| --- | --- |
| [`identifier.account:<id>`](ref:principal/identifier.account:<id>) | A player's portal account: the same on every server. [`player.Account`](ref:property/Player.Account) is `account:<id>`, so a player's principal is `'identifier.' .. player.Account`. |
| [`identifier.romevi:<profile>`](ref:principal/identifier.romevi:<profile>) | A player's ROME VI profile. |
| [`player.<id>`](ref:principal/player.<id>) | A player, by their server id ([`player.Id`](ref:property/Player.Id)), while they are on. |
| [`group.<name>`](ref:principal/group.<name>) | A group the owner makes up: `group.mod`, `group.vip`. |
| [`group.admin`](ref:principal/group.admin) | Admins. The server's owner is always in it, and it is allowed `command`. In the game that does not cover the server's own commands that change the server: those need `command.<name>` itself. |
| [`resource.<name>`](ref:principal/resource.<name>) | A resource: what its [`Command.Run`](ref:function/Command.Run) runs as. |
| [`builtin.everyone`](ref:principal/builtin.everyone) | Everyone. |

A player's identifiers, the account first, are
[`player:GetIdentifiers()`](ref:method/Player:GetIdentifiers).

## Who writes the lists

The owner, in `permissions.toml`, and with [`add_ace`](ref:command/add_ace) and
[`add_principal`](ref:command/add_principal) on the console. If your resource needs an object of its
own, say so in its description, with the line to add. [`test_ace`](ref:command/test_ace) on the
console shows whether a principal is allowed an object, and why.

See [the owners' Permissions](../owners/permissions.md).

## Changing permissions while the server runs

A resource that gives and takes permissions (an admin menu that makes someone a moderator, a
shop that sells a VIP rank) runs the four permission commands, [`add_ace`](ref:command/add_ace),
[`remove_ace`](ref:command/remove_ace), [`add_principal`](ref:command/add_principal) and
[`remove_principal`](ref:command/remove_principal), with
[`Command.Run`](ref:function/Command.Run). They run as the principal `resource.<name>`, so the
owner allows the resource each command it uses once, in `permissions.toml`:

```toml
[permissions.resource.staff]
allow = [
    "command.add_principal",
    "command.remove_principal",
]
```

```lua
Command.Register('makemod', function(player, args)
    local target = args[1]
    Command.Run(('add_principal player.%d group.mod'):format(target.Id))
    return target.Name .. ' is a moderator until they leave'
end, { restricted = true, params = { { name = 'player', type = 'player' } } })
```

- The line runs after the current tick; `Command.Run` says only that it will run. A script that
  must know asks [`player:IsAllowed`](ref:method/Player:IsAllowed) or
  [`Permission.IsAllowed`](ref:function/Permission.IsAllowed) on a later tick.
- Without the owner's lines the command is refused, and the console logs a warning that names
  the resource and the line to add.
- **What lasts.** A change made this way lasts until the server restarts, and nothing is written
  to `permissions.toml`. `player.<id>` is that player while they are on: what is given to it goes
  when they leave. `identifier.account:<id>` is the same player on every visit. A rank that must
  outlast a restart is kept by the resource (in [Storage](storage.md) or a database) and added
  again when it starts and when the player joins.

```lua
Player.OnJoining(function(player)
    if Storage.Get('mod:' .. player.Account) then
        Command.Run(('add_principal identifier.%s group.mod'):format(player.Account))
    end
end)
```
