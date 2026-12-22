// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// Gathering what a console line printed. The console has no end-of-answer mark, so an answer
// ends when the server has printed nothing for a short while, or when the longest wait is over.
// The timers are passed in so tests drive them by hand.

/** How long the server stays silent before an answer counts as finished, in milliseconds. */
export const QUIET_MS = 400;

/** How long a console line waits for its output by default, in milliseconds. */
export const DEFAULT_WAIT_MS = 2000;

/** The longest wait a tool call may ask for, in milliseconds. */
export const MOST_WAIT_MS = 30000;

/** The shortest wait a tool call may ask for, in milliseconds. */
export const LEAST_WAIT_MS = 100;

/** The real timers. */
export const REAL_TIMERS = { setTimeout, clearTimeout };

/** A wait asked for in a tool call, kept between the least and the most. */
export function clampWait(asked, fallback = DEFAULT_WAIT_MS) {
  const wait = Number.isFinite(Number(asked)) && Number(asked) > 0 ? Number(asked) : fallback;
  return Math.min(Math.max(Math.round(wait), LEAST_WAIT_MS), MOST_WAIT_MS);
}

/**
 * The lines `lines` gets after line number `start`: once it has been quiet for `quietMs` after
 * a line, or once `waitMs` has passed.
 */
export function collectAfter(lines, start, { waitMs, quietMs = QUIET_MS, timers = REAL_TIMERS }) {
  return new Promise((resolve) => {
    let quietTimer = null;
    const finish = () => {
      stopWatching();
      timers.clearTimeout(longestTimer);
      if (quietTimer !== null) {
        timers.clearTimeout(quietTimer);
      }
      resolve(lines.after(start));
    };
    const longestTimer = timers.setTimeout(finish, waitMs);
    const onLine = () => {
      if (quietTimer !== null) {
        timers.clearTimeout(quietTimer);
      }
      quietTimer = timers.setTimeout(finish, quietMs);
    };
    const stopWatching = lines.watch(onLine);
    if (lines.count > start) {
      onLine();
    }
  });
}
