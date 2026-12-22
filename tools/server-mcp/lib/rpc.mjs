// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// The MCP stdio transport: one JSON-RPC 2.0 message per line in, one reply per line out.

import { callTool, TOOLS } from "./tools.mjs";

/** The MCP protocol version this tool speaks when the client names none. */
export const PROTOCOL = "2025-06-18";

/** How this tool introduces itself. */
export const SERVER_INFO = { name: "romevi-server", version: "1.0.0" };

/** JSON-RPC's error codes. */
const PARSE_ERROR = -32700;
const METHOD_NOT_FOUND = -32601;

function reply(id, result) {
  return { jsonrpc: "2.0", id, result };
}

function failure(id, code, message) {
  return { jsonrpc: "2.0", id, error: { code, message } };
}

async function toolCall(context, params) {
  try {
    const { text, isError } = await callTool(context, params?.name, params?.arguments ?? {});
    return { content: [{ type: "text", text }], isError };
  } catch (error) {
    return { content: [{ type: "text", text: `error: ${error.message}` }], isError: true };
  }
}

/** The reply to one message, or null for a notification (a message without an id). */
export async function answer(context, message) {
  const { id, method, params } = message;
  if (id === undefined || id === null) {
    return null;
  }
  switch (method) {
    case "initialize":
      return reply(id, {
        protocolVersion: params?.protocolVersion ?? PROTOCOL,
        capabilities: { tools: {} },
        serverInfo: SERVER_INFO,
      });
    case "ping":
      return reply(id, {});
    case "tools/list":
      return reply(id, { tools: TOOLS });
    case "tools/call":
      return reply(id, await toolCall(context, params));
    default:
      return failure(id, METHOD_NOT_FOUND, `there is no method ${method}`);
  }
}

/** The reply to one line of input, or null when none is due. */
export async function answerLine(context, line) {
  if (line.trim() === "") {
    return null;
  }
  let message;
  try {
    message = JSON.parse(line);
  } catch {
    return failure(null, PARSE_ERROR, "the line is not JSON");
  }
  if (message === null || typeof message !== "object" || Array.isArray(message)) {
    return null;
  }
  return answer(context, message);
}
