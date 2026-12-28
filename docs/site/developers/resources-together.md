---
title: Resources together
description: Offer functions to other resources and call theirs, start in the right order, send events between resources, and hear resources start and stop.
audience: developers
order: 12
section: Scripting
---

# Resources together

Each resource runs in its own state: two resources never see each other's variables. They
work together in three ways:

- **Exports**: a resource offers functions, and others call them.
- **Events**: a resource raises an event, and every resource that hears it gets it.
- **Hooks** about resources: [`Resource.OnStarted`](ref:hook/Resource.OnStarted) and
  [`Resource.OnStopping`](ref:hook/Resource.OnStopping).

## Exports and imports

[`Resource.Export(name, fn)`](ref:function/Resource.Export) offers a function.
[`Resource.Import(resource)`](ref:function/Resource.Import) gives another resource's exports, as
a table of functions.

A resource `bank`, with this manifest:

```toml
# manifest.toml
description = "Keeps players money"
scripts = ["server.lua"]
```

and this `server.lua`:

```lua
local balances = {}

Resource.Export('GetBalance', function(player)
    return balances[player] or 0
end)

Resource.Export('AddMoney', function(player, amount)
    balances[player] = (balances[player] or 0) + amount
end)
```

A resource `shop`, which uses it:

```toml
# manifest.toml
description = "Sells water"
scripts = ["server.lua"]
dependencies = ["bank"]
```

```lua
local bank = Resource.Import('bank')

Command.Register('balance', function(player)
    if not player then return end
    bank.AddMoney(player, 10)
    print(player.Name .. ' has ' .. bank.GetBalance(player))
end)
```

- **Exports are called with a dot**: `bank.GetBalance(player)`. There is no `self` and no
  resource-name argument. A colon is an error that says to use a dot.
- **An export runs in the caller's thread**, so it may wait, and the caller waits with it.
- **`Resource.Import` of a resource that is not running raises**; so does calling an export of a
  resource that has stopped since. Name the resource under `dependencies` so it starts first.
- **The table is live**: an export added later is there, and after the other resource restarts
  the same table calls its new exports. Reading a name it does not export is an error that names
  the closest one.
- A resource offers at most 128 exports, each named in 1 to 64 characters.

### What crosses

Arguments and results cross between the two resources' states:

| Value | Arrives as |
| --- | --- |
| A number, a string, a boolean, a vector, a table | A copy. A change on one side does not reach the other. |
| An API object (`Player`, `Vehicle`, `Bucket`...) | The other resource's object for the same thing, so it works as a table key there too (`balances[player]` above). |
| A function | A function that calls back into the resource it came from. It cannot wait. |
| A promise | A promise of the other side. |
| A `Timer`, a `Handler`, a coroutine | Nothing: it raises in the script that sends it. |

## Dependencies

The manifest's [`dependencies`](ref:manifest/dependencies) lists the resources
that must start first. Each starts once, before this one, and one that fails keeps this one from
starting. See [The manifest](manifest.md).

## Events between resources

[`Event.Emit(name, ...)`](ref:function/Event.Emit) raises an event for every resource that hears
it with [`Event.On(name, fn)`](ref:function/Event.On). Unlike an export, the emitting resource
does not need to know who listens, and gets nothing back.

In `bank`:

```lua
Command.Register('payday', function(player)
    if not player then return end
    Event.Emit('bank:paid', player, 100)
end)
```

In any resource:

```lua
Event.On('bank:paid', function(player, amount)
    print(player.Name .. ' was paid ' .. amount)
end)
```

An event is delivered at the next server tick, and its values cross as an export's do. See
[Hooks and events](events.md#a-resources-own-events).

## Who is calling

[`Resource.GetCaller()`](ref:function/Resource.GetCaller) names the resource the running code
runs for:

| Where | `Resource.GetCaller()` |
| --- | --- |
| In an export | The resource that called it. Its own name when it called its own export through `Resource.Import`. |
| In a handler of a resource's own event (`Event.On`) | The resource that emitted it, this one included. |
| In a function another resource passed, which it now calls back | The resource that calls it. |
| Anywhere else: a hook of the server, a command, a timer, the top level | `nil` |

It holds for the whole thread, also after a wait. A thread you make from there
([`Thread.Create`](ref:function/Thread.Create), a timer) has none: read it first and keep it.

An export that only one resource may call checks it before it does anything:

```lua
local balances = {}

Resource.Export('AddMoney', function(account, amount)
    local caller = Resource.GetCaller()
    if caller ~= 'jobs' then
        error(('AddMoney is for the jobs resource only, not %s'):format(tostring(caller)), 2)
    end
    balances[account] = (balances[account] or 0) + amount
    return balances[account]
end)
```

An event handler can do the same, and ignore an event any other resource emitted under its
name:

```lua
Event.On('bank:paid', function(player, amount)
    if Resource.GetCaller() ~= 'bank' then return end
    print(player.Name .. ' was paid ' .. amount)
end)
```

## Resources starting and stopping

```lua
Resource.OnStarted(function(name)
    print(name .. ' started')
end)

Resource.OnStopping(function(name)
    if name == Resource.Name then
        print('Stopping, with ' .. Player.Count() .. ' players on')
    end
end)
```

- Both hear every resource, this one included: compare `name` with
  [`Resource.Name`](ref:property/Resource.Name), this resource's name.
- A `Resource.OnStopping` handler cannot wait: the resource is going. Do what must be done at
  once (`Storage.Set`, `Database.Execute` return at once).
- When a resource stops, its handlers, commands, exports, threads and timers go with it.
