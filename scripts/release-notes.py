#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Patch notes for a release, from the commits since the product's last release.

    python scripts/release-notes.py <product name> <version> [previous release] > notes.md

Whoever writes a commit writes its patch notes, in the commit message (AGENTS.md, "Patch
notes"): a `Patch notes:` line, then one line per change, each starting with its group.

    Patch notes:
    - Fixed: Other players' grenades no longer show bullets.
    - Under the hood: The server package keeps empty resource folders.

The notes are those lines from every commit since the previous release, under the bold groups
New, Improved, Fixed and Under the hood. A commit without a `Patch notes:` section is covered
by its subject under Under the hood; `Patch notes: none` and commits that change no file add
nothing. Correct the notes on the portal with publish-to-portal.py's `notes` command.
"""

import re
import subprocess
import sys

# Never named in anything players read: taken out of a line, never the line itself.
HIDDEN = re.compile(r"\b(darner|cnf|victory)\b", re.IGNORECASE)
# The portal keeps notes of at most this many characters (releases.notes) and refuses longer ones.
NOTES_MOST = 20000
# The groups, in the order players read them.
GROUPS = ("New", "Improved", "Fixed", "Under the hood")
INTERNAL = "Under the hood"
HEADER = re.compile(r"^patch notes:\s*(none)?\s*$", re.IGNORECASE)
NOTE = re.compile(r"^[-*]\s*(new|improved|fixed|under the hood)\s*:\s*(.+)$", re.IGNORECASE)
TRAILER = re.compile(r"^[A-Za-z-]+: \S")
SKIP_CI = re.compile(r"\s*\[skip ci\]", re.IGNORECASE)
# Between commits in the log, and between a commit's message and its file count.
COMMIT_START = "\x1e"
MESSAGE_END = "\x1f"


def commits(previous):
    # Every commit since the previous release, newest first; with none yet, every commit there is.
    span = [f"{previous}..HEAD"] if previous else []
    command = ["git", "log", "--no-merges", "--shortstat", f"--format={COMMIT_START}%B{MESSAGE_END}"]
    out = subprocess.run([*command, *span], capture_output=True, text=True, encoding="utf-8")
    if out.returncode != 0:
        out = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", check=True)
    for block in out.stdout.split(COMMIT_START)[1:]:
        message, _, stat = block.partition(MESSAGE_END)
        if stat.strip():
            yield message.strip()


def notes_of(message):
    # (group, line) pairs: the commit's own notes, else its subject as internal work.
    lines = message.splitlines()
    subject = SKIP_CI.sub("", lines[0]).strip() if lines else ""
    for index, line in enumerate(lines):
        header = HEADER.match(line.strip())
        if not header:
            continue
        if header.group(1):
            return []
        found = []
        for note in lines[index + 1:]:
            match = NOTE.match(note.strip())
            if match:
                group = next(name for name in GROUPS if name.lower() == match.group(1).lower())
                found.append((group, match.group(2).strip()))
            elif note.strip() and not TRAILER.match(note.strip()):
                break
        if found:
            return found
    return [(INTERNAL, subject)] if subject else []


def written(log):
    grouped = {name: [] for name in GROUPS}
    for message in log:
        for group, line in notes_of(message):
            line = re.sub(r"  +", " ", HIDDEN.sub("", line)).strip()
            if line and line not in grouped[group]:
                grouped[group].append(line)
    parts = [f"**{name}**\n" + "\n".join(f"- {line}" for line in lines) for name, lines in grouped.items() if lines]
    return "\n\n".join(parts) or "- Maintenance and fixes."


def fitted(notes):
    # Notes longer than the portal keeps lose their last lines to one line that counts them.
    if len(notes) <= NOTES_MOST:
        return notes
    lines = notes.splitlines()
    kept = []
    for count, line in enumerate(lines):
        rest = f"- And {sum(1 for left in lines[count:] if left.startswith('- '))} more changes."
        if len("\n".join([*kept, line, rest])) > NOTES_MOST:
            return "\n".join([*kept, rest])
        kept.append(line)
    return "\n".join(kept)


def main(argv):
    if len(argv) < 2:
        sys.exit(__doc__)
    previous = argv[2] if len(argv) > 2 and argv[2] else None
    sys.stdout.reconfigure(encoding="utf-8")
    print(fitted(written(commits(previous))))


if __name__ == "__main__":
    main(sys.argv[1:])
