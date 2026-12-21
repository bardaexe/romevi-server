---
title: Driving a dev server from an AI assistant
description: An MCP server that lets an AI assistant start your development server, type console commands, read the log, list players and resources and restart a resource while it changes your scripts.
audience: developers
order: 28
section: Going further
---

# Driving a dev server from an AI assistant

When an AI assistant (Claude Code, Codex, Cursor or another MCP client) writes a resource for
you, it works best when it can try what it wrote: restart the resource, read the errors on the
console, change the script and try again. **romevi-server-mcp** gives it that. It is a small
[MCP](https://modelcontextprotocol.io) server that runs your development server and hands the
assistant its console.

It starts the server itself, as its own child process, and types into the server's console the
way a service manager does. It opens no network port, needs no password and reads none of the
server's files (not `server.cfg`, not the database).

> **Only for a development server on your own PC.** Whoever uses the assistant has the server's
> console, with every admin command. Use a server with `set development_mode on` and no license
> key (see [Testing with bots](../owners/testing-with-bots.md)), never your public server.

## What you need

- A development server folder: `romevi-server init` in a new folder, then `set development_mode
  on` and no `license_key` line in its `server.cfg`.
- Node.js 20 or newer. The tool has no other dependencies.
- The tool itself. It comes with the server: the `tools/server-mcp` folder of the server package,
  next to the program, holds `romevi-server-mcp.mjs` and its `lib` folder. Keep the two
  together; nothing needs installing.

## Connecting the assistant

The tool is started by the assistant, with the path to the server program:

```text
node <server folder>/tools/server-mcp/romevi-server-mcp.mjs --server <path to romevi-server> [--dir <server folder>] [--config <file.cfg>] [--start]
```

Give full paths: the assistant may start the tool from another folder, and relative paths are
read from there.

| Option | What it does |
|---|---|
| `--server` | The `romevi-server` program (`romevi-server.exe` on Windows). Required. |
| `--dir` | The server's folder, with its `server.cfg`, `resources` and `db`. The program's own folder when left out. |
| `--config` | A `.cfg` file to run instead of `server.cfg` (as `romevi-server serve --config`). |
| `--start` | Start the server as soon as the assistant connects. Without it the server starts on `server_start`. |

In Claude Code:

```text
claude mcp add --transport stdio romevi-server -- node <server folder>/tools/server-mcp/romevi-server-mcp.mjs --server <server folder>/romevi-server --dir <server folder>
```

On Windows the program is `romevi-server.exe`, for example:

```text
claude mcp add --transport stdio romevi-server -- node C:\romevi-dev\tools\server-mcp\romevi-server-mcp.mjs --server C:\romevi-dev\romevi-server.exe --dir C:\romevi-dev
```

In a client that takes a JSON list of servers (`.mcp.json`, `.cursor/mcp.json` and similar):

```json
{
  "mcpServers": {
    "romevi-server": {
      "command": "node",
      "args": ["<server folder>/tools/server-mcp/romevi-server-mcp.mjs", "--server", "<server folder>/romevi-server", "--dir", "<server folder>"]
    }
  }
}
```

Don't start the same server by hand at the same time: two servers can't share a port or a
database.

## The tools

| Tool | What it does |
|---|---|
| `server_start`, `server_stop` | Start the server, or close it with `quit` so its resources stop cleanly (killed if it hasn't closed after 15 seconds). |
| `server_status` | Whether it runs, its process id, whether the log said it is in development mode, and the number of the last output line. |
| `server_command` | Type one console line and get what it printed: any of the server's commands (`help` lists them) or one a resource registered. |
| `server_log` | The output kept so far (the last 5000 lines): after a line number, only lines with some text, or only errors and warnings. |
| `players` | The console's `players`. |
| `resources` | The console's `resources`: running, stopped or failed with why, and the script time. |
| `resource` | `start`, `stop`, `restart` or `ensure` one resource or a `[category]`, and what the log said about it. |

A console line is at most 1024 bytes, on one line. The console has no end-of-answer mark, so a
command's answer is what the server printed until it went quiet for a moment (or the call's
`wait_ms` passed). Something that prints later, such as a resource that takes long to start, is
in `server_log`: each answer from `server_log` gives `last`, the number to ask from next time.

## A typical loop

1. `server_start`, then `server_log` with `problems` to see that every resource started.
2. The assistant edits a script, then calls `resource` with `restart` and the resource's name.
3. It reads the answer, or `server_log` with `filter` set to the resource's name, for errors (see
   [Debugging](debugging.md) for how errors read).
4. For a change that needs a second player, it can start [bots](../owners/testing-with-bots.md)
   in another terminal and look at `players`.
5. `server_stop` at the end.

What runs in a player's game (in-game functions, natives, pages) still needs a person in the
game: the tool sees only the server.
