---
title: Commands
description: Register commands for the console and players, describe their arguments and options, restrict them, and show the server's replies.
audience: developers
order: 8
section: Scripting
---

# Commands

[`Command.Register`](ref:function/Command.Register) adds a command that the console and players
can run. Describe its arguments, and the console explains and completes it, and wrong input is
refused before the handler runs.

## A command

```lua
Command.Register('heal', function(player)
    if not player then return end
    player:SetHealth(200)
end)
```

`Command.Register(name, handler, options?)`:

- `name` is one word of up to 64 bytes; a leading `/` is left out. A resource has at most 64
  commands. Registering a name again replaces its handler.
- The handler is `handler(player, args, raw, options)`:
  - `player` is the [`Player`](ref:class/Player) who ran it, or nil for the console and for a
    resource's [`Command.Run`](ref:function/Command.Run). A command that needs a player starts
    with `if not player then return end`.
  - `args` is the words after the name, as a list.
  - `raw` is the whole line, as typed.
  - `options` holds the `--options` given (below).
- The handler runs as a thread, so it may wait.
- What the handler returns is its answer to whoever ran the command (below).

```lua
Command.Register('say', function(player, args, raw)
    local who = player and player.Name or 'console'
    print(who .. ' typed: ' .. raw)
end)
```

## Answering

A handler answers whoever ran the command by returning the text:

```lua
Command.Register('whoami', function(player)
    if not player then return 'You are the console' end
    return 'You are ' .. player.Name .. ', player ' .. player.Id
end)
```

- A player's answer goes to [`Command.OnReply`](ref:hook/Command.OnReply), so that a chat
  resource shows it to them (see [Replies](#replies)). The console's is printed on the server
  console, and so is the answer to a resource's [`Command.Run`](ref:function/Command.Run).
- It may be a string, a number, or a value that `tostring` writes: an object answers as
  `Player 3 (Ana)`, a vector as `Vector3(1.0, 2.0, 3.0)`.
- A handler that waits answers when it returns, to the same player.
- Returning nothing, or `''`, answers nothing. Up to 2048 bytes go; the rest is cut.
- Returning anything else, such as `true` or a plain table, is an error in the script.

## Describing the arguments

The third argument is a table, a [`CommandOptions`](ref:shape/CommandOptions):

| Field | Meaning |
| --- | --- |
| `restricted` | `true`: only for those allowed `command.<name>` (below). False if left out. |
| `help` | What it does, for `help` and the console: one line of up to 200 characters. |
| `params` | Its arguments, in order: a list of [`CommandParam`](ref:shape/CommandParam). |
| `options` | Its `--options`: a list of [`CommandFlag`](ref:shape/CommandFlag). |

A command with no `params` and no `options` takes any words: they are all in `args`. As soon as it
describes one, a line with too many or too few is refused with how the command is used.

```lua
Command.Register('heal', function(player, args)
    local target = args[1]
    target:SetHealth(200)
    return target.Name .. ' was healed'
end, {
    restricted = true,
    help = 'Heal a player',
    params = { { name = 'target', type = 'player', help = 'Who to heal' } },
})
```

Each param is `{ name, type, optional, choices, help }`. Its `type` decides what the handler gets
in `args`:

| `type` | Takes | The handler gets |
| --- | --- | --- |
| `'string'` (the default) | Any word | The word |
| `'number'` | A number | A number |
| `'integer'` | A whole number | A number |
| `'boolean'` | `true`, `false`, `on`, `off`, `yes`, `no`, `1`, `0` | A boolean |
| `'player'` | A connected player's id | The `Player` |
| `'resource'` | A resource's name | The name |
| `'text'` | The rest of the line from its first word; last only | The text as typed, spaces included, as the last entry of `args` |

- A word that does not fit is refused with the command's usage (`usage: heal <target>`), and
  the handler does not run.
- `optional = true` params come after the required ones.
- `choices` lists the only words a param takes:

```lua
Command.Register('team', function(player, args)
    if not player then return end
    player:SetTeam(args[1])
    return 'You joined ' .. args[1]
end, {
    params = { { name = 'team', choices = { 'red', 'blue' } } },
})
```

- Names of params, options and choices, and an option's `value`, are 1 to 32 letters, digits,
  `_` and `-`. A command has at most 16 params and 16 options, a param at most 32 choices. Each
  `help` is one line of up to 200 characters.
- A `'text'` param comes last: it is everything from its first word to the end of the line,
  `--` words included, so the options go before it.

## Options

An option is a `--name` flag, given anywhere in the line before a `'text'` param. Each is
`{ name, value, help }`:
without `value` it is a plain flag, and `options.name` is `true` when it was given; with `value`
it takes the word that follows (`--reason spam`, or `--reason=spam`), and `options.reason` is
that word.

```lua
Command.Register('announce', function(player, args, raw, options)
    local text = args[1]
    if options.loud then
        text = text:upper()
    end
    print(text)
end, {
    params = { { name = 'message', type = 'text' } },
    options = { { name = 'loud', help = 'In capitals' } },
})
```

The options are taken out of `args`: `/announce --loud doors open at nine` gives the handler
`{ 'doors open at nine' }` and `options.loud == true`. In `/announce doors open --loud` the
`--loud` is part of the text.

## Restricted commands

Who may run a command is decided by the server's ACE lists, with the object `command.<name>`:

- **Restricted** (`restricted = true`): only principals allowed `command.<name>`. Admins are:
  every server starts with [`command`](ref:ace/command) allowed to
  [`group.admin`](ref:principal/group.admin).
- **Not restricted**: anyone, unless an ACE denies `command.<name>`.
- **The console** may always run every command.

The server checks before the handler runs, so a restricted command's handler needs no check of
its own. A player who may not run it gets `Command unavailable or not permitted.` through
[`Command.OnReply`](ref:hook/Command.OnReply).

The owner hands a restricted command to others in `permissions.toml`:

```toml
[permissions.group.mod]
allow = ["command.heal"]
```

See [Permissions](permissions.md) for asking the lists from a script, and
[the owners' Permissions](../owners/permissions.md) for writing them.

## Running a command

[`Command.Run(line)`](ref:function/Command.Run) runs a command line as this resource, the
principal `resource.<name>`:

```lua
Command.Register('restartshops', function()
    print(Command.Run('restart shops'))
end, { restricted = true })
```

[`player:RunCommand(line)`](ref:method/Player:RunCommand) runs it as a player, with their
permissions, as if they had typed it:

```lua
Command.Register('wave', function(player)
    if not player then return end
    print(player.Name .. ' waves')
end)

Key.OnPressed('E', function(player)
    player:RunCommand('wave')
end)
```

- A line is up to 1023 characters, with or without the leading `/`.
- Both return true once the line is queued: it runs after this tick, and the server checks the
  ACEs then. `player:RunCommand` returns false once the player left.
- A resource needs `command.<name>` allowed for the server's own commands (`restart`, `kick`,
  `set`, `restart_server`...) and for restricted ones. A refused line is logged on the console
  with the line the owner must add:

```toml
[permissions.resource.admin-menu]
allow = ["command.restart"]
```

### The server's own commands

`player:RunCommand` also runs the server's own commands (`status`, `restart`, `set`...) for a player who is
allowed `command.<name>` or signed in with the RCON password. `command` alone, which admins have, is enough only
for the harmless ones (`players`, `resources`, `kick`...). Your resource then acts with that player's
rights, so the owner has to allow it first:

```toml
[permissions.resource.my-chat]
allow = ["console.chat"]
```

- Without it the player is told so, and the console says what to add. `kick`, `ban`, `unban`, `money` and the
  resources' commands need no such permission.
- Pass on only what the player wrote. A line your script makes up runs with their rights too.
- A long answer comes to `Command.OnReply` one line at a time, 100 lines at most.
- `/rcon` opens a field of ROME VI's own for the password, and your resource never sees what is typed there.
  Do not ask for that password yourself.
- A command of a resource goes before one of the server's by the same name, except for `rcon`.

### Restarting the server

`restart shops` restarts one resource. [`restart_server`](ref:command/restart_server) restarts
the whole server: every resource stops, the server closes and its program starts again at once,
with the same settings. A resource may run it only when the owner allows it
`command.restart_server`:

```toml
[permissions.resource.admin-menu]
allow = ["command.restart_server"]
```

```lua
Command.Register('restartserver', function()
    if not Resource.IsAllowed('command.restart_server') then
        print('Add "command.restart_server" to allow under [permissions.resource.' .. Resource.Name .. '] in permissions.toml')
        return
    end
    Command.Run('restart_server')
end, { restricted = true })
```

- Players get no notice and no countdown: their connections close as at any stop, and their
  games reconnect by themselves once the server is up. A resource that wants to tell them
  something does it itself first.
- Every resource gets [`Resource.OnStopping`](ref:hook/Resource.OnStopping), as when the server
  stops.
- All of `command` is not enough: the owner names `command.restart_server` itself.
- A resource is refused while the server has run for less than a minute, so a script that asks
  as it starts cannot keep the server restarting. A second ask while a restart is under way is
  refused too.
- `Command.Run` still returns true: a refusal is in the console's log, with its reason.

## Replies

ROME VI has no chat of its own. What the server answers a player's command (a refusal, a usage,
the result of `kick`), and what a command's handler returns, comes to
[`Command.OnReply`](ref:hook/Command.OnReply), so that a resource can show it: usually a chat
resource, in its page.

```lua
Nui.OnCallback('say', function(player, data)
    player:RunCommand(tostring(data.text))
end)

Command.OnReply(function(player, text)
    Nui.Send(player, { reply = text })
end)
```

Here the page calls `Nui.call('say', { text = line })` with what the player typed, and shows
each reply. See [Pages](pages.md). A real chat also limits a message's length and rate, and
escapes the text before the page shows it: see [Security](security.md).

The server package's example resource `chat` is such a chat, ready to copy: `T` opens the line,
Enter sends it and Escape leaves; a line that starts with `/` runs as a command and its answer
shows to that player only, anything else goes to everyone. It allows lines of 1 to 256 bytes
and at most 5 lines in 10 seconds per player, shows what players write as text only, and offers
other resources three exports: `Send(target, author, text)` (`target` a player, a list of
players, or nil for everyone), `Clear(target)` and `Check(name, fn)`.

`Check` lets another resource hold a line back before it is sent, for a word filter or a mute
list. `fn(player, text)` runs for each line to everyone once it is within the length and rate
limits (not for commands, and not for what resources `Send`):

- Returning nothing or `true` lets the line pass.
- `false` holds it back without a word, for a resource that shows the line its own way.
- `false, reason` holds it back and tells the player `Not sent: <reason>` (up to 200 bytes of
  it).

Each resource keeps up to 8 checks, by name, run in the order given; the first that holds a line
back wins. Giving a name again replaces that check, and `Check(name, nil)` removes it. A check
cannot wait: one that fails or tries to lets the line pass, and its error is printed once.

A resource's checks go when it stops, and all of them when the chat stops. A restart stops the
old copy before the new one starts, so checks given at the top of a script come back with their
resource. Give them in [`Resource.OnStarted`](ref:hook/Resource.OnStarted), for your own
resource and for `chat`, and they also come back when the chat starts again.

```lua
-- manifest.toml: dependencies = ['chat'], so the chat runs first.
local muted = {}

local function check(player, text)
    if muted[player.Id] then return false, 'you are muted' end
    if text:lower():find('badword', 1, true) then return false, 'mind your words' end
end

Resource.OnStarted(function(name)
    if name == Resource.Name or name == 'chat' then
        Resource.Import('chat').Check('words', check)
    end
end)
```
