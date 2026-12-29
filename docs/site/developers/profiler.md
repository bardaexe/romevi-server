---
title: The profiler
description: See what each resource costs the server, record which of its functions run and how long, and open the recording in a viewer.
audience: developers
order: 28
section: Going further
---

# The profiler

The server always counts what each resource costs. When one is slow, a recording shows which of its
functions it is. Both are on the server's console, with [`profiler`](ref:command/profiler).

## What each resource costs

```text
romevi › profiler
  resource      script ms/s  turn avg/max µs  memory MB  events in/out  net kB/s out/in    db /s  timers  threads
  shops                12.4         124/2310        3.1       41.0/2.5          8.2/0.3      6.0       3        2
  chat                  0.3            3/210        0.9        1.0/1.0          0.4/0.1      0.0       0        1
  over 2.0 s and 200 turns of the resources' thread
```

| Column | What it is |
| --- | --- |
| `script ms/s` | How long its scripts ran in each second of real time: events, timers, threads and commands together. |
| `turn avg/max µs` | The same for one turn of the resources' thread, on average and in the longest turn, in microseconds. |
| `memory MB` | What its scripts keep. A resource may use 16 MiB. |
| `events in/out` | How many times a second something reached its handlers, and how many events it emitted. |
| `net kB/s out/in` | What its pages, natives and in-game functions sent to players' games, and what those sent back. |
| `db /s` | Database work a second: each statement or transaction of [`Database`](ref:class/Database) and each read or write of [`Storage`](ref:class/Storage) is one. |
| `timers`, `threads` | Timers that are set and threads that wait, now. |

The figures are worked out anew every two seconds. A resource that just started shows after two
seconds. The busiest resource comes first.

All resources share one thread. A turn that takes long holds up every resource, so look at the longest
turn too: a resource that is cheap on average may still stop everything for 50 ms once a minute.

Three things to know when you read them:

- A call to another resource's export counts for both: for the one that called, and for the one
  that ran.
- Waiting costs nothing. A thread in `Thread.Wait` or an `Await` is not running.
- The bytes are those of pages, natives and in-game functions. Players, vehicles and the rest of the world
  are the server's own traffic: `status` shows it.

## Recording functions

```text
romevi › profiler start shops 20
✓ recording shops for 20 seconds; `profiler stop` ends it sooner
```

| Command | What it records |
| --- | --- |
| `profiler start` | Every running resource, for 30 seconds |
| `profiler start 60` | Every running resource, for 60 seconds |
| `profiler start shops` | One resource, for 30 seconds |
| `profiler start shops 20` | One resource, for 20 seconds |
| `profiler stop` | Ends the recording now |

A recording lasts 1 to 300 seconds, and one runs at a time. While it runs, the recorded scripts are
slower, because every call is timed: record one resource when you can, and do not compare the times with
those of `profiler` without a recording. When none runs, nothing is timed.

A resource that may run `profiler` can start and end a recording too. It is told that this was asked for, not
what came of it: what stands against it is in the server's log.

Do what is slow while it records. Afterwards `profiler` shows the functions that ran longest themselves,
not counting what they called:

```text
  The last recording: the functions that ran longest themselves
       812.4 ms     24000 calls  shops · distance (server/zones.lua:14)
       120.9 ms       400 calls  shops · refresh (server/zones.lua:31)
```

A function is named as its caller names it. A function that has no name shows as `(function)`, with its file
and line. `api/...` files are ROME VI's own, and `the server's own` is what ROME VI does in the server for a call.

## Opening the recording

The whole recording is a file in the `profiles` folder beside `server.toml`, named by its time, such as
`20261229-101500.speedscope.json`. Open <https://www.speedscope.app> in a browser and drop the file on it; the
site reads it in your browser. Choose a resource at the top.

- **Left Heavy** and **Time Order** show the calls: what is below a function was called by it, and the wider it is,
  the longer it took.
- **Sandwich** lists every function with its own time and all its time.

The calls are added up: each way through your scripts is drawn once, as wide as all its calls together. So the
picture shows how much, not when. The number of calls of each function is in the file under `functions`.

The server keeps the 20 newest recordings and deletes older ones. Other files in the folder stay. A
recording holds the names of functions, files and lines, and no values.

A resource with very many different ways through its scripts reaches the recording's size. The server then says
so, and further calls are counted at the function that made them. A resource that stops or restarts while it
is recorded takes its part with it.

## In-game functions

What an [in-game function](in-game-functions.md) costs is spent in the player's game, so the server cannot
record it. Record it in your own game: set the environment variable `ROMEVI_SCRIPT_PROFILE=1` (on
Windows: `setx ROMEVI_SCRIPT_PROFILE 1` in a terminal, then start the launcher again; `setx
ROMEVI_SCRIPT_PROFILE 0` turns it off), and join your server.

Your game then writes a file a minute, and one when you leave, into the `profiles` folder of the framework's
home folder, `framework\home\profiles` in the game build's folder. The files open the same way, and the 20
newest are kept. At most 50 resources are recorded at once. Only the player can switch this
on, on their own PC; the files stay there, and no server hears of them.
