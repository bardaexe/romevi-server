---
title: Commands
description: Register commands for the console and players, describe their arguments, and build the chat that lets players type them.
audience: developers
order: 6
section: Scripting
---

# Commands

[`RegisterCommand`](ref:function/RegisterCommand) adds a command that the console and players
can run. It works as on FiveM, with one addition: you can describe the command's arguments, so
the console completes them and wrong input is refused before your handler runs.

## A simple command

```lua
RegisterCommand('heal', function(player, args, raw)
    local target = tonumber(args[1]) or player
    print(('heal %d (asked by %d)'):format(target, player))
end, true)
```

- `player` is who ran it: a player's id, or `0` for the console.
- `args` is the words after the command's name. `raw` is the whole line.
- The third argument, `restricted`, decides who may run it:
  - `true`: only principals allowed `command.heal`. Admins are, by default.
  - `false`: anyone, unless an ACE denies `command.heal`.

See [Permissions](../owners/permissions.md) for how owners hand commands out.

## Describing the arguments

Give a fourth argument, a spec, and the console completes the command with Tab, `help heal`
explains it, and wrong input is refused with the command's usage before your handler runs:

```lua
RegisterCommand('heal', function(player, args, raw, options)
    local target = tonumber(args[1])
    local amount = tonumber(args[2] or '100')
    if not options.silent then
        print(('healing %s by %d'):format(GetPlayerName(target), amount))
    end
end, true, {
    help = 'Heal a player',
    params = {
        { name = 'player', type = 'player', help = 'Who to heal' },
        { name = 'amount', type = 'number', optional = true, help = 'Health to give (100)' },
    },
    options = {
        { name = 'silent', help = 'Do not tell them' },
        { name = 'reason', value = 'text', help = 'Logged with the heal' },
    },
})
```

- A param's `type` is `string` (the default), `number`, `player` (an id on the server),
  `resource`, `boolean` or `text` (the rest of the line; last only).
- `optional` params come after the required ones.
- `choices = { 'day', 'night' }` limits a param to those words.
- Options are `--name` flags, or `--name value` and `--name=value` when they have a `value`.
  The handler's fourth argument holds them: `options.silent` is `true` when `--silent` was
  given, `options.reason` is its text.
- Names are letters, digits, `_` and `-`.

## How players run commands

ROME VI has **no chat of its own**, so a player cannot type a command until a resource lets
them. The usual way is a chat resource with a page: the page sends what the player typed to
the server script, which runs it **as that player** with
[`ExecuteCommand(line, player)`](ref:function/ExecuteCommand). The player's ACEs decide, and
`source` in the command's handler is the player.

A minimal chat's server script:

```lua
-- The page calls fetch(`https://${GetParentResourceName()}/say`, { method: 'POST', body: JSON.stringify({ text }) })
RegisterNUICallback('say', function(data, cb)
    local player, text = source, tostring(data.text or '')
    if text:sub(1, 1) == '/' then
        ExecuteCommand(text, player)             -- /kick 3 spamming
    else
        SendNUIMessage(-1, { action = 'line', from = GetPlayerName(player), text = text })
    end
    cb('ok')
end)

-- What the server answers to a player's command: refused, its usage, a moderation result.
AddEventHandler('romevi:commandReply', function(player, text)
    SendNUIMessage(player, { action = 'line', from = 'server', text = text })
end)
```

A player who may not run the command gets `Command unavailable or not permitted.` through
[`romevi:commandReply`](ref:event/romevi:commandReply).

A real chat would also limit message length and rate, and escape the text before the page
shows it: see [Security](security.md).

## Running commands from a resource

`ExecuteCommand(line)` without a player runs the line as the resource itself,
`resource.<its name>`:

```lua
ExecuteCommand('restart shops')
```

The server's own commands (`stop`, `kick`, `set`...) and restricted commands need
`command.<name>` allowed for the resource. Other resources' unrestricted commands run unless
denied. A refused line is logged with the ACE the owner must add:

```text
command   warning: admin-menu ran ExecuteCommand("restart shops"), refused: it is not allowed command.restart; server.cfg needs `add_ace resource.admin-menu command.restart allow`
```

## Keys instead of commands

For something a player does often, a key is friendlier than a command:

```lua
RegisterKeyMapping('openshop', 'Open the shop', 'keyboard', 'E')
AddEventHandler('openshop', function()
    local player = source
    -- decide here whether they may open it
end)
```

See [Events](events.md#keys-and-page-callbacks).
