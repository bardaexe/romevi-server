// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// The tools an MCP client sees, and what each call does with the server.

import { clampWait, collectAfter, REAL_TIMERS } from "./collect.mjs";
import { selectLines } from "./lines.mjs";

/** How many lines `server_log` gives back by default. */
const DEFAULT_LOG_LINES = 200;

/** The most lines one `server_log` call gives back. */
const MOST_LOG_LINES = 2000;

/** How long a resource change waits for the log to say what happened, in milliseconds. */
const RESOURCE_WAIT_MS = 5000;

/** A resource's folder name, or a [category] of them. */
const RESOURCE_NAME = /^(\[[A-Za-z0-9_.-]+\]|[A-Za-z0-9_.-]+)$/;

/** What `resource` may do to one, as the console's command of the same name. */
const RESOURCE_ACTIONS = ["start", "stop", "restart", "ensure"];

const waitMs = {
  type: "integer",
  description: "The longest wait for its output in milliseconds (default 2000, at most 30000).",
};

export const TOOLS = [
  {
    name: "server_start",
    description: "Start the ROME VI server (it does not start until asked, unless the tool was started with --start).",
    inputSchema: { type: "object", properties: {} },
  },
  {
    name: "server_stop",
    description: "Close the server with quit (its resources stop cleanly); killed if still running after 15 s.",
    inputSchema: { type: "object", properties: {} },
  },
  {
    name: "server_status",
    description: "Whether the server runs, its process id, whether its log said it is in development mode, and the number of the last output line.",
    inputSchema: { type: "object", properties: {} },
  },
  {
    name: "server_command",
    description: "Type one line in the server console (help lists the commands; a resource's own commands work too) and get what it printed.",
    inputSchema: {
      type: "object",
      properties: { line: { type: "string", description: "The console line, at most 1024 bytes." }, wait_ms: waitMs },
      required: ["line"],
    },
  },
  {
    name: "server_log",
    description: "The server's output (log and console answers): lines numbered above `since` (the `last` of an earlier answer), optionally only those containing `filter`, or only errors and warnings.",
    inputSchema: {
      type: "object",
      properties: {
        since: { type: "integer", description: "Only lines after this number (default: all kept lines)." },
        filter: { type: "string", description: "Only lines containing this text, in any case." },
        problems: { type: "boolean", description: "Only errors, failures and warnings." },
        most: { type: "integer", description: "At most this many lines, the newest (default 200, at most 2000)." },
      },
    },
  },
  {
    name: "players",
    description: "Who is on the server: id, name, admin, bucket and account (the console's players).",
    inputSchema: { type: "object", properties: {} },
  },
  {
    name: "resources",
    description: "Every resource, running, stopped or failed (with why), and its script time (the console's resources).",
    inputSchema: { type: "object", properties: {} },
  },
  {
    name: "resource",
    description: "Start, stop, restart or ensure a resource (or a [category]) and get what the log said about it.",
    inputSchema: {
      type: "object",
      properties: {
        action: { type: "string", enum: RESOURCE_ACTIONS },
        name: { type: "string", description: "The resource's folder name, or a [category]." },
        wait_ms: { ...waitMs, description: "The longest wait for its output in milliseconds (default 5000, at most 30000)." },
      },
      required: ["action", "name"],
    },
  },
];

/** One output line as a tool shows it. */
function shown(entry) {
  return entry.stream === "mcp" ? `[server-mcp] ${entry.text}` : entry.text;
}

/** Types `line` and gives back the lines printed after it. */
async function run(context, line, wait) {
  const start = context.lines.count;
  context.server.send(line);
  const entries = await collectAfter(context.lines, start, { waitMs: wait, timers: context.timers });
  return entries.length === 0 ? "(no output)" : entries.map(shown).join("\n");
}

function log(context, args) {
  const since = Number.isInteger(args.since) ? args.since : 0;
  const most = Math.min(Math.max(Number(args.most) || DEFAULT_LOG_LINES, 1), MOST_LOG_LINES);
  const entries = selectLines(context.lines.after(since), { filter: args.filter, problems: args.problems, most });
  return JSON.stringify({ last: context.lines.count, lines: entries.map(shown) });
}

function resourceLine(args) {
  const action = String(args.action ?? "");
  const name = String(args.name ?? "");
  if (!RESOURCE_ACTIONS.includes(action)) {
    throw new Error(`action is one of ${RESOURCE_ACTIONS.join(", ")}`);
  }
  if (!RESOURCE_NAME.test(name)) {
    throw new Error("a resource is named by its folder (letters, digits, . _ -) or a [category]");
  }
  return `${action} ${name}`;
}

/** One tool call: `{ text, isError }`. `context` holds the server, its lines and the timers. */
export async function callTool(context, name, args = {}) {
  const timers = context.timers ?? REAL_TIMERS;
  const withTimers = { ...context, timers };
  switch (name) {
    case "server_start":
      return { text: context.server.start(), isError: false };
    case "server_stop":
      return { text: await context.server.stop(), isError: false };
    case "server_status":
      return { text: JSON.stringify(context.server.status()), isError: false };
    case "server_command":
      return { text: await run(withTimers, args.line, clampWait(args.wait_ms)), isError: false };
    case "server_log":
      return { text: log(context, args), isError: false };
    case "players":
    case "resources":
      return { text: await run(withTimers, name, clampWait(args.wait_ms)), isError: false };
    case "resource":
      return { text: await run(withTimers, resourceLine(args), clampWait(args.wait_ms, RESOURCE_WAIT_MS)), isError: false };
    default:
      return { text: `there is no tool ${name}`, isError: true };
  }
}
