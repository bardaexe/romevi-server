---
title: The server panel
description: Control your server from its page on the portal, let others help, plan restarts, and what stays on your machine.
audience: owners
order: 6
section: Running a server
---

# The server panel

Your server's page on the portal has a panel: its state, players, resources, console, settings,
statistics, backups and a set-up from templates. Open **Servers**, pick the server and press
**Open the panel**. It works in any browser, on a phone too.

There is nothing to install. When your server starts with its license key, it links itself to the
panel. The server only asks; nobody connects to it. It opens no port, and you change nothing in your
router or firewall.

## What you can do there

| Page | What it is for |
| --- | --- |
| Overview | Is the server up, how many played in the last day, its response time, new warnings and errors, resources that failed or are slow, the next planned restart, the last backup and the last actions. Restart, stop, and start it again |
| Players | Who is on and who was. Notes for your staff, warnings, kicks and bans, and what was done before |
| Resources | Start, stop and restart them; the load, memory and traffic of each; recordings of what their functions cost |
| Console | The log as it comes, a search of the last 30 days, and commands |
| Settings | The `.toml` files and your resources' text files, checked before they are saved, with the versions before |
| Statistics | Players over time, time played, how players left, speed, memory and crashes |
| Backups | Make, download, delete and put back [backups](databases-and-backups.md#backups) of all the server keeps |
| Set-up | Begin from a [template](templates.md) |
| People | Who else may help, and what each may do |
| Log | Every action: who, what and when |

A part your server cannot do yet is shown as unavailable.

Most settings count from the next restart. The page says so after you save.

## Your password again

Before anything that can change or carry away the whole server, the portal asks for your password again:

- saving a file under **Settings**, or a password of the server;
- using a template;
- running a console command;
- downloading, putting back and deleting a backup;
- adding people, changing their rights and removing them.

It then does what you asked for, and does not ask again for 15 minutes in this browser. Signing out, or a new
password for your account, ends that. This goes for the people you added too, each with their own password.
Looking, restarting and stopping the server, work with players and making a backup need no password.

If your account has no password, the portal offers to email you a link that sets one.

## Let others help

Under **People**, add someone by their username on the portal and tick what they may do:

| Right | Allows |
| --- | --- |
| `view` | The state and the statistics. Everyone you add has it |
| `players` | Warn, kick, ban, unban, notes |
| `resources` | Start, stop and restart resources, and measure them |
| `console` | Read the log, and run **every** console command |
| `settings` | Change the server's files, scripts included, and its passwords. Download recordings |
| `power` | Restart, stop and start the server |
| `backups` | Make, download, put back and delete backups |
| `setup` | Use templates |

> **`console`, `settings`, `backups` and `setup` are for people you trust with the whole server.** A console
> command or a changed script can do anything the server can, and a backup holds everything your resources saved.

The overview shows each person only what their rights cover.

Only you can add people or change their rights. They can leave by themselves.

## See what a resource costs

Under **Resources**, **Load** lists what each running resource takes, now or since it started: the
time of its scripts, its memory of the most it may have, its events, traffic and database calls.
The scripts of all resources share one processor core, so a resource that takes 50 ms or more of
each second is marked.

**Recordings** measures single functions. Pick a resource or all, and for how long; play as usual
meanwhile. The page then lists the 20 functions that took the most time themselves. The whole
recording is a file in your server's `profiles` folder. Download it and open it at
[speedscope.app](https://www.speedscope.app), which draws it in your browser. It holds your
scripts' names and paths, so the download needs the right `settings`.

## Your server decides too

Your server checks every order itself, by a table that only you can change, on the server's own
machine. The panel cannot change this table, whoever uses it:

```toml
[portal_control]
enabled = true
rights = ["view", "players", "resources", "power"]
accounts = ["anna", "ben"]
statistics = true
```

- `enabled = false` turns control from the portal off. The page then shows only what every server's
  page shows.
- `rights` is the most the portal may be used for on this server, by you or anyone else.
- `accounts` lists, by their usernames on the portal, the only people besides you whose orders count. Empty: everyone you added.
- `statistics = false` sends the portal no statistics.

A few other settings are changed on the server's machine only too: `development`, the table `[rcon]` with
its password, where the database is (`host`, `port`, `tls` and `ca_file` under `[database]`), and `folder`
under `[backups]`. The panel's console refuses them as well, also in a file it applies with `exec`.

Restart the server after a change here. Each key: [server.toml](server-toml.md#the-portals-panel-and-planned-restarts).

## What stays on your machine

| | Where it is |
| --- | --- |
| Settings, scripts, passwords | On your machine. The portal passes text on between your browser and the server, and stores none of it |
| Passwords (`secrets.toml`) | Never shown: the page says whether one is set, and you can give a new one |
| The license key | Never shown, and never changed from the portal: you write it in `secrets.toml` yourself |
| Databases and backups | On your machine. A download goes through the portal to your browser and is not stored on the way |
| Notes on players, and what was done to them | In your server's `db/world.sqlite` |
| The log | In your server's `logs` folder, 30 days of it, at most 128 MiB |
| The versions before of each file you changed | In your server's `panel/history` folder, the last 20 of each file |

On Linux, only the user the server runs as can read the `logs` and `panel` folders.

The portal stores who may do what, the log of actions, and the hourly statistics: sums of the whole server,
without any player's name or account. It keeps them for 400 days, and you can delete the statistics at any
time.

## Restarts, stops and crashes

A restart or stop from the panel can wait a while; players are then told in the game when it comes, and
again as it gets near. You can plan restarts at times of day:

```toml
[restarts]
at = ["05:00", "17:00"]
warn_minutes = 15
```

The times are by the clock of the server's machine.

With the panel on, or with planned restarts, the server runs as two processes of the same program: a
small one that stays, and the server. The small one starts the server again after a restart, a stop you
take back, or a crash:

- After a crash it waits 5 seconds, then twice as long each time.
- After more than 5 crashes in 10 minutes it stops trying. The panel then shows the server's last
  lines; correct what is wrong and press **Start**.
- `quit` on the console, Ctrl+C, closing the window and stopping the service end both.

If the server does not start because of a mistake in a file, the panel still opens the console and the
settings: correct the file there and start it. A configuration file that is no valid TOML at all is
corrected on the server's machine: the server cannot tell what it lets the portal do.

In Docker, or under a hosting company's own panel, this works the same; a restart there also starts
both again. That panel may go on showing the server as running after a **Stop** here, because the first
process waits: see [AMP and the portal's panel](amp.md#amp-and-the-portals-panel).

## When the portal cannot be reached

The server runs on, and players notice nothing. The panel does not work until the portal is back; the
server's own [console](console.md) always does. Planned restarts and the start after a crash do not need the
portal.

## It says "not connected"

- The server must run with a license key; a [development server](testing-with-bots.md) has no panel.
- `portal_control.enabled` must be `true`. The log says at the start when it is off.
- The machine must reach the portal over https. Look for `portal` lines in the log.
- A server older than this feature has no panel: [update it](updating.md).
- After you make a new license key, write it in `secrets.toml` and restart the server.
