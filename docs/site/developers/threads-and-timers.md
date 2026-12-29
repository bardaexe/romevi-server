---
title: Threads and timers
description: Waiting, repeating and doing two things at once: Thread, Timer, Server.OnTick and Promise.
audience: developers
order: 6
section: Scripting
---

# Threads and timers

A script often has to wait: five seconds before a respawn, an answer from the web, a player's
game. This page has everything that waits or repeats: [`Thread`](ref:class/Thread),
[`Timer`](ref:class/Timer), [`Server.OnTick`](ref:hook/Server.OnTick) and
[`Promise`](ref:class/Promise).

## Where a script can wait

Every place a script runs is a thread:

- the top level of each script, while the resource starts;
- every handler of a hook, an event or a page callback;
- every command;
- every call of a timer;
- every function given to [`Thread.Create`](ref:function/Thread.Create).

So [`Thread.Wait`](ref:function/Thread.Wait), [`promise:Await()`](ref:method/Promise:Await) and
every other waiting call work anywhere, with one exception:
[`Resource.OnStopping`](ref:hook/Resource.OnStopping). The resource is going, so a handler there
that waits fails with:

```text
Thread.Wait: the resource is stopping, so Resource.OnStopping handlers cannot wait
```

A thread that waits lets everything else run. Nothing runs at the same moment as your code:
the server goes on with the other threads, and comes back to this one when its wait is over.

## Thread

| Function | What it does |
| --- | --- |
| [`Thread.Wait(ms)`](ref:function/Thread.Wait) | Pauses this thread for `ms` milliseconds. 0 or nothing waits for the next server tick. |
| [`Thread.Create(fn, ...)`](ref:function/Thread.Create) | Runs `fn(...)` as a new thread, from the next server tick. |

```lua
Player.OnDied(function(player)
    Thread.Wait(5000)
    player:Spawn(Vector3(-990.0, -2700.0, 20.0))
end)
```

```lua
Thread.Create(function(name)
    for i = 3, 1, -1 do
        print(name, i)
        Thread.Wait(1000)
    end
end, 'countdown')
```

The top level of a script may wait too. It goes on from the next tick, and the resource's next
script starts at once:

```lua
print('Starting in five seconds')
Thread.Wait(5000)
print('Started')
```

`ms` is a whole number of milliseconds, 0 or more: `Thread.Wait(1.5 * 1000)` is accepted
(1500.0 is whole), `Thread.Wait(1000 / 3)` is an error. Write `Thread.Wait(math.floor(ms))` for
a computed delay.

A resource has at most 128 threads: those it created, its timers, and its handlers that are
waiting. One more raises. A thread may run 100,000 instructions between two waits; a loop
that never waits is stopped (see [Server scripts](server-scripts.md)).

## Timer

| Function or method | Returns | What it does |
| --- | --- | --- |
| [`Timer.After(ms, fn)`](ref:function/Timer.After) | `Timer` | Calls `fn()` once, after `ms`. |
| [`Timer.Every(ms, fn)`](ref:function/Timer.Every) | `Timer` | Calls `fn()` every `ms`, until cancelled. |
| [`Timer.Now()`](ref:function/Timer.Now) | `integer` | Milliseconds since the server started. |
| [`Timer.ServerNow()`](ref:function/Timer.ServerNow) | `integer?` | The server's clock, the same on the server and in every player's game. |
| [`timer:Cancel()`](ref:method/Timer:Cancel) | `boolean` | Stops it; false when it had already ended. |
| [`timer:IsActive()`](ref:method/Timer:IsActive) | `boolean` | Whether it will still call. |

```lua
Timer.Every(30000, function()
    print(Player.Count(), 'players online')
end)
```

```lua
Player.OnJoining(function(player)
    Timer.After(60000, function()
        if player:IsConnected() and not player:IsSpawned() then
            print(player.Name, 'is still not in the world after a minute')
        end
    end)
end)
```

```lua
local countdown = Timer.Every(1000, function()
    print('Server time:', Timer.Now())
end)

Command.Register('stopclock', function()
    print('Stopped:', countdown:Cancel(), 'active:', countdown:IsActive())
end)
```

- Each call runs as a thread, so it may wait. A timer counts as one of the resource's 128
  threads.
- A call of `Timer.Every` that is still waiting when the next is due is not started again until
  it ends. A call that is late does not make the next ones come sooner.
- `timer:Cancel()` does not stop a call that is already running: it goes on to its end.
- A resource's timers stop when it stops.

### A clock everyone shares

`Timer.Now()` is the server's own count on the server, but in an in-game function it is the
player's game's own timer, which started when that game did. When the server and its players'
games must agree on a moment (a countdown, a cooldown, "the race starts at"), use
[`Timer.ServerNow()`](ref:function/Timer.ServerNow): the server's clock in milliseconds, which
every game reckons from what the server sends it.

- In a game it is within a few milliseconds of the server's on an even line; a line slower one
  way than the other shifts it by half the difference. It never runs backwards.
- In a game it is `nil` until the game has heard from the server's world.
- It counts from 0 when the server starts and starts again at 0 after 4,294,967,296 ms (about
  49.7 days of running), on both sides alike: compare two readings by their difference.

```lua
local countdown = InGameFunction(function(startAt)
    while Timer.ServerNow() == nil or Timer.ServerNow() - startAt < 0 do
        Thread.Wait(0)
    end
    print('Go!')
end)

Command.Register('race', function()
    countdown:RunForAll(Timer.ServerNow() + 5000)
end)
```

Every player's game prints `Go!` at the same moment, five seconds after the command, however
long the function took to reach it.

## Server.OnTick

[`Server.OnTick(fn)`](ref:hook/Server.OnTick) calls `fn(elapsedMs)` at every server tick, with
the milliseconds since the one before. It is the server's own pace, at most 100 ticks a second,
and not a clock: for "every so often" use `Timer.Every`, and for "how long since" use
`Timer.Now()`. A handler that is still waiting when the next tick comes is not started again
until it ends.

```lua
local total = 0

Server.OnTick(function(elapsedMs)
    total = total + elapsedMs
    if total >= 60000 then
        total = 0
        print('Another minute of ticks')
    end
end)
```

## Promise

A promise is a value that arrives later. What needs an answer from outside the server gives one:
[`Http.Get`](ref:function/Http.Get) and the other requests, and
[`player:GetProfile`](ref:method/Player:GetProfile). What runs in a player's game gives a
[`Task`](ref:class/Task), which is a promise too. A script can make its own.

A promise is `'pending'` until it settles, once: `'resolved'` with values, or `'rejected'` with a
reason.

| Function or method | Returns | What it does |
| --- | --- | --- |
| [`Promise.New(executor?)`](ref:function/Promise.New) | `Promise` | A new pending promise. `executor(resolve, reject)` is called at once, if given. |
| [`promise:Resolve(...)`](ref:method/Promise:Resolve) | | Settles it with values. Only the first `Resolve` or `Reject` counts. |
| [`promise:Reject(reason)`](ref:method/Promise:Reject) | | Settles it as failed. |
| [`promise:Await()`](ref:method/Promise:Await) | the values | Waits in this thread until it settles; returns its values, or raises its reason. |
| [`promise:Then(onResolved?, onRejected?)`](ref:method/Promise:Then) | `Promise` | Calls one of the two when it settles, without waiting; returns a promise of what that returns. |
| [`promise:GetState()`](ref:method/Promise:GetState) | `string` | `'pending'`, `'resolved'` or `'rejected'`. |
| [`Promise.All(promises)`](ref:function/Promise.All) | `Promise` | Resolves with the list of every result, in order; rejects with the first failure. |
| [`Promise.First(promises)`](ref:function/Promise.First) | `Promise` | Settles as the first of them to settle does. |
| [`Promise.Map(items, fn)`](ref:function/Promise.Map) | `Promise` | `Promise.All` of `fn(item)` for each item. |

### Await

`promise:Await()` waits in the thread that calls it, and gives every value the promise was
resolved with. The waiting thread sleeps and costs the server nothing until the promise settles;
then it goes on at that tick or the next. `task:Await()` and `player.Native.Await` wait the same
way.

```lua
Command.Register('later', function()
    local promise = Promise.New(function(resolve)
        Timer.After(1000, function()
            resolve('Ana', 3)
        end)
    end)
    local name, id = promise:Await()
    print(name, id)
end)
```

When the promise is rejected, `Await` raises its reason as it is, without a position. Catch it
with `pcall`:

```lua
Command.Register('fail', function()
    local promise = Promise.New()
    promise:Reject('no answer')
    local ok, reason = pcall(function() return promise:Await() end)
    print(ok, reason)
end)
```

When the player a task waited on left, or the resource is stopping, the waiting thread ends
quietly instead, with one line in the debug log.

### Then

`promise:Then` does not wait. Its functions run when the promise settles, in the code that
settled it, so they should not wait themselves. It gives a new promise of what the function
returns; a function that returns a promise is followed, so `Then` can chain:

```lua
Command.Register('size', function()
    Http.Get('https://example.com/hello.txt')
        :Then(function(response)
            return #(response.body or '')
        end)
        :Then(function(size)
            print('The page has', size, 'bytes')
        end)
    print('Asked; the answer comes later')
end)
```

The second function hears a rejection. A `Then` without one hands the rejection on to the
promise it returns.

```lua
Command.Register('maybe', function()
    local promise = Promise.New()
    promise:Then(nil, function(reason)
        print('Failed:', reason)
    end)
    promise:Reject('out of luck')
end)
```

### Making your own

```lua
local firstSpawn = Promise.New()

Player.OnSpawned(function(player)
    firstSpawn:Resolve(player.Name)
end)

Thread.Create(function()
    print('The first player to spawn was', firstSpawn:Await())
end)
```

Only the first `Resolve` counts, so later spawns change nothing. Resolving with another promise
follows it: the promise settles when that one does, as it does.

```lua
Command.Register('state', function()
    local promise = Promise.New()
    print(promise:GetState())
    promise:Resolve(1)
    print(promise:GetState())
end)
```

### Many at once

`Promise.All`, `Promise.First` and `Promise.Map` take a list. An item that is not a promise
counts as already resolved with itself. `Promise.All` and `Promise.Map` list each promise's
first value.

```lua
Command.Register('fastest', function()
    local response = Promise.First({
        Http.Get('https://example.com/one.txt'),
        Http.Get('https://example.com/two.txt'),
    }):Await()
    print('First answer:', response.status)
end)
```

```lua
Command.Register('pages', function()
    local urls = { 'https://example.com/a.txt', 'https://example.com/b.txt' }
    local responses = Promise.Map(urls, function(url)
        return Http.Get(url)
    end):Await()
    for i, response in ipairs(responses) do
        print(urls[i], response.status)
    end
end)
```

### Rejections nobody handles

A rejection that nothing handles by the end of the tick (no `Then`, no `Await`, no promise built
on it) is logged as the resource's error, with the traceback of where it was rejected:

```lua
Command.Register('oops', function()
    local promise = Promise.New()
    promise:Reject('nobody listens')
end)
```

```text
shops/unhandled rejection: nobody listens
```

The traceback follows that line. At most eight are logged a tick, then one line with how many
more there were. A `Task`'s rejections never are: a failure in the game is on the console
already, and the others were asked for (cancelled) or are quiet (the player left, the resource
stopped).

Promises are cheap: a script may make and settle a great many of them in one go.

## Doing two things at once

A thread does one thing at a time. To do two, start them both and wait for both.

Two requests at once, with `Promise.All`: both are sent before the thread waits.

```lua
Command.Register('both', function()
    local results = Promise.All({
        Http.Get('https://example.com/a.txt'),
        Http.Get('https://example.com/b.txt'),
    }):Await()
    print(results[1].status, results[2].status)
end)
```

Two threads, each with its own waits:

```lua
Command.Register('race', function()
    Thread.Create(function()
        Thread.Wait(2000)
        print('Two seconds')
    end)
    Thread.Wait(1000)
    print('One second')
end)
```

A repeating job beside the rest: a timer, which never holds up the code that started it.

```lua
Player.OnSpawned(function(player)
    local reminder = Timer.Every(60000, function()
        print(player.Name, 'has', player:GetHealth(), 'health')
    end)
    Thread.Wait(300000)
    reminder:Cancel()
end)
```

## Next

- [HTTP](http.md): the requests that give promises.
- [In-game functions](in-game-functions.md): tasks, the promises of a player's game.
- [Events](events.md): hooks, which all run as threads.
