---
title: The console from elsewhere
description: Use the server's console from the game's chat, over RCON and from your editor, and how the RCON password is kept safe.
audience: owners
order: 6
section: Running a server
---

# The console from elsewhere

The server's window is not the only way to its [console](console.md). There are two more:

- **In the game**, a player writes a command in the chat. They need a permission for it, or the RCON password.
- **Over RCON**, a tool on this PC or another machine signs in with the password: the ROME VI extension for
  Visual Studio Code, or one of your own.

Both run the same commands as the window and show the same answers. What each player or tool is answered
goes to them alone.

## Set the password

RCON is off until you set a password. There is none by default.

1. Write it in `secrets.toml`, beside `server.toml`:

   ```toml
   # secrets.toml
   [rcon]
   password = "..."
   ```

2. Restart the server. The console says where it takes tools.

The password has at least 12 characters, at least 6 of them different, and is not one of those people try
first. With a weaker one the server runs, but RCON and the sign-in in the game stay off and the console says
why; `romevi-server check` says it too. Let a password manager make one.

> **Whoever has this password may do everything you can do on the console**: stop the server, ban players,
> give out permissions. Give it to nobody you would not give the server's window. For everybody else use
> permissions, which open one command at a time.

To change it, write another one and restart the server. Everybody who was signed in has to sign in again.

## Settings

| Key | What it does | Console |
| --- | --- | --- |
| [`rcon.password = "..."`](ref:setting/rcon_password) | The password, in `secrets.toml`. Not set: RCON is off, and nobody can sign in in the game either | restart |
| [`rcon.listen = "ip:port"`](ref:setting/rcon_listen) | The address and TCP port for tools. `"127.0.0.1:46061"` when not set: this PC only. `""`: no port at all, only the sign-in in the game | restart |
| [`rcon.players = true\|false`](ref:setting/rcon_players) | Whether players may sign in with the password in the game. `true` when not set | `rcon_players` |

### Tools on another machine

```toml
[rcon]
listen = "0.0.0.0:46061"
```

Open TCP port 46061 in the firewall for the addresses you work from, and for no others. A tunnel (SSH, a VPN)
is safer still: then `listen` stays as it is. A development server takes tools from this PC only, whatever
`listen` says.

## In the game

The server's package has an example resource `chat`. In it, a line that starts with `/` is a command, and the
answer shows to that player only.

### Let the chat pass on the server's commands

A resource passes on what players write, so it acts with their rights. Therefore one resource, your chat, has
to be allowed to pass lines on to the server's own commands. Write this in `permissions.toml`, with your chat's
name:

```toml
[permissions.resource.chat]
allow = ["console.chat"]
```

Without it, the server's own commands from the chat are refused, and the console says how to allow them. `kick`, `ban`,
`unban`, `money` and the resources' own commands work without it. **Allow it to no resource you have not read
or do not trust.** Whatever such a resource passes on runs with the rights of the player it names.

### With a permission

A player who is allowed `command.<name>` runs that command from the chat:

```toml
[permissions.group.mod]
members = ["identifier.account:9c41-0b..."]
allow = ["command.status", "command.restart"]
```

Now `/status` and `/restart hud` work for them, and nothing else of the server's does. 
**Admins need it too.** `group.admin` is allowed `command`, which covers only these of the server's commands
in the game: `help`, `clear`, `players`, `admins`, `resources`, `kick`, `ban`, `unban` and `money`. Every other one, also one a later version
adds, needs a permission by its own name:

```toml
[permissions.group.admin]
allow = ["command.status", "command.restart"]
```

Think before you give these to anyone, since they lead to all the others:

- `command.add_ace`, `command.add_principal` and `command.admin`: they can give themselves and others any permission.
- `command.exec` and `command.set`: they change the server's settings.
- `command.start`, `command.restart`, `command.ensure` and `command.refresh`: they run whatever is in the resources' folders.
- `command.quit`: it stops the server.

`test_ace group.admin command.quit` on the console says whether the permission is enough in the game.

When a resource has a command of the same name, the chat runs the resource's.

### With the password

1. Write `/rcon` in the chat, alone.
2. A field opens over the game. Type the password and press Enter. Escape closes it.
3. You are the server's console until you leave, for 12 hours at most. `/rcon out` ends it earlier.

The field is ROME VI's own, not a resource's. What you type is shown as dots, goes over the encrypted
connection straight to the server's own code, and reaches no resource, no chat, no log and no other player.

> **Never write the password in the chat.** The server refuses `/rcon <password>`, but the chat has seen it by
> then: change the password.

A resource you install could draw a field that looks like this one. Type the password only into a field that opened
right after you wrote `/rcon`, and only on a server whose resources you trust.

## In Visual Studio Code

The ROME VI extension signs in to the server and restarts a resource when you save one of its files.

1. Run **ROME VI: Sign In to Server** from the command palette and type the password. The extension keeps it in
   the secret storage of Visual Studio Code, never in a settings file.
2. Turn on the setting `romevi.rcon.restartOnSave`.
3. Save a file of a resource. The status bar says that it restarted, or why it did not.

Only resources that the server runs, or that failed to start, are restarted; one you stopped stays stopped. A script with mistakes in it is not
restarted, so the running one goes on. **ROME VI: Run Server Command** runs any line, and **ROME VI: Show Server
Log** follows the server's log. For a server on another machine, set `romevi.rcon.address`. In a workspace you
do not trust, all of this is off.

## Wrong passwords

- After 5 wrong passwords in 10 minutes, an address is locked out for 15 minutes. In the game the player's
  account is locked out too. While it lasts not even the right password is looked at.
- A tool has 10 seconds to sign in, and one try for each connection.
- At most 4 tools connect from one address at a time, and 16 are signed in at once.
- A tool that asks nothing for an hour is signed out, and every sign-in ends after 12 hours.

## Who did what

The server writes each sign-in, each wrong password and each command to `db/rcon_audit.log`, with the time and
who it was: the address of a tool, or the name and id of a player. It never holds a password, and what a
secret setting is set to is left out. At 1 MiB the file becomes `rcon_audit.log.old` and a new one begins. The
console shows the same lines under the topic `rcon`. On Linux, only the user the server runs as can read the
file.

## Write your own tool

RCON is TCP with TLS 1.3. Each side sends one JSON object a line, in UTF-8.

**The certificate** is one the server makes for itself at each start, so your program must accept a certificate no
authority signed. That is safe only together with the two proofs below: they are over this certificate, so
nobody between you and the server can pass them on.

**Signing in.** The server speaks first:

```json
{"t":"hello","v":1,"salt":"...","rounds":600000,"nonce":"..."}
```

Work out, with `salt` and both nonces as the bytes their Base64 stands for:

| Value | How |
| --- | --- |
| `key` | PBKDF2 with HMAC-SHA-256 over the password, `salt` and `rounds`, 32 bytes |
| `certificate` | SHA-256 of the server's certificate in DER form |
| Your proof | HMAC-SHA-256 with `key` over `romevi-rcon-1 client`, your nonce, the server's nonce and `certificate`, one after the other |
| The server's proof | The same with `romevi-rcon-1 server` in front |

Refuse to go on when `rounds` is below 600000: a false server could ask for a proof that is cheap to guess from.
Then send your own 32 random bytes and your proof, and what your tool is called in the log:

```json
{"t":"login","nonce":"...","proof":"...","as":"my tool"}
```

```json
{"t":"welcome","proof":"...","server":"My ROME VI server","protocol":"42","seconds":43200}
```

**Compare the server's proof with the one you worked out, and close the connection when it differs.**

A refused sign-in says `{"t":"refused","why":"password"}` and the connection ends. `why` is also `locked` (with
`retry`, the seconds to wait), `busy`, `form` (a line that could not be read) or `late`.

**Requests.** Each may carry an `id`, a number that comes back with its answer. A line has at most 8 KiB.

| Request | Answer |
| --- | --- |
| `{"t":"run","id":1,"line":"restart hud"}` | `{"t":"answer","id":1,"ok":true,"lines":["..."],"closes":false}`. `closes` is true when the server stops with it |
| `{"t":"resources","id":2}` | `{"t":"resources","id":2,"resources":[...]}`, each with `name`, `category`, `state` (`running`, `stopped` or `failed`), `why` and `script_time` (microseconds a second) |
| `{"t":"resource","id":3,"do":"restart","name":"hud"}` | As `run`. `do` is `start`, `stop`, `restart` or `ensure` |
| `{"t":"status","id":4}` | `{"t":"status","id":4,"name":"...","players":3,"slots":32,"protocol":"42","uptime":5400}` |
| `{"t":"log","id":5,"on":true,"after":120}` | An answer, then `{"t":"log","missed":0,"entries":[...]}` whenever there are new lines, each with `number`, `at` (milliseconds since 1970), `level`, `topic` and `message`. Without `after` it begins with the last lines the server still has |
| `{"t":"bye"}` | None: the connection ends |

An answer holds what the command said right away. What a command goes on to do later shows in the log.
