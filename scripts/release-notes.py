#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Patch notes for a release, from the commits since the product's last release.

    python scripts/release-notes.py <product name> <version> [previous release] [written notes] > notes.md

Whoever writes a commit writes its patch notes, in the commit message (AGENTS.md, "Patch
notes"): a `Patch notes:` line, then one line per change, each starting with its group.

    Patch notes:
    - Fixed: Other players' grenades no longer show bullets.
    - Under the hood: The server package keeps empty resource folders.

A group may also stand on a line of its own, with its changes below it, and a change may go on in
the next line, indented:

    Patch notes:
    Fixed
    - Other players' grenades no longer show bullets, also when they
      are thrown from a car.

The notes are those lines from every commit since the previous release, under the bold groups
New, Improved, Fixed and Under the hood. A commit without a `Patch notes:` section is covered
by its subject under Under the hood; `Patch notes: none` and commits that change no file add
nothing. Correct the notes on the portal with publish-to-portal.py's `notes` command.

A release too large for that has its notes written by hand, in the file named last: when it changed
since the previous release, it is the notes, whole. The next release goes by the commits again.
"""

import re
import subprocess
import sys
from pathlib import Path

# Never named in anything players read: taken out of a line, never the line itself.
HIDDEN = re.compile(r"\b(darner|cnf|victory)\b", re.IGNORECASE)
# Another company's mark, once our working title of the overlay in the game.
MARK = re.compile(r"\boverlay\b", re.IGNORECASE)
OVERLAY = "overlay"
# The portal keeps notes of at most this many characters (releases.notes) and refuses longer ones.
NOTES_MOST = 20000
# The groups, in the order players read them.
GROUPS = ("New", "Improved", "Fixed", "Under the hood")
INTERNAL = "Under the hood"
HEADER = re.compile(r"^patch notes:\s*(none)?\s*$", re.IGNORECASE)
NOTE = re.compile(r"^[-*]\s*(new|improved|fixed|under the hood)\s*:\s*(.+)$", re.IGNORECASE)
GROUP = re.compile(r"^(?:\*\*)?(new|improved|fixed|under the hood)(?:\*\*)?:?$", re.IGNORECASE)
PLAIN = re.compile(r"^[-*]\s+(.+)$")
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


def group_named(text):
    return next(name for name in GROUPS if name.lower() == text.lower())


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
        found, group = [], None
        for note in lines[index + 1:]:
            text = note.strip()
            match = NOTE.match(text)
            heading = GROUP.match(text)
            plain = PLAIN.match(text)
            if match:
                found.append((group_named(match.group(1)), match.group(2).strip()))
            elif heading:
                group = group_named(heading.group(1))
            elif plain and group:
                found.append((group, plain.group(1).strip()))
            elif found and text and note[:1].isspace():
                found[-1] = (found[-1][0], f"{found[-1][1]} {text}")
            elif text and not TRAILER.match(text):
                break
        if found:
            return found
    return [(INTERNAL, subject)] if subject else []


def written(log):
    grouped = {name: [] for name in GROUPS}
    for message in log:
        for group, line in notes_of(message):
            line = re.sub(r"  +", " ", HIDDEN.sub("", MARK.sub(OVERLAY, line))).strip()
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


def by_hand(file, previous):
    # The notes written for this release: the file, when the previous release had another or none.
    path = Path(file)
    if not path.is_file():
        return None
    if previous:
        before = subprocess.run(["git", "show", f"{previous}:{path.as_posix()}"], capture_output=True)
        if before.returncode == 0 and before.stdout.decode("utf-8").split() == path.read_text(encoding="utf-8").split():
            return None
    return path.read_text(encoding="utf-8").strip()


def main(argv):
    if len(argv) < 2:
        sys.exit(__doc__)
    previous = argv[2] if len(argv) > 2 and argv[2] else None
    sys.stdout.reconfigure(encoding="utf-8")
    notes = by_hand(argv[3], previous) if len(argv) > 3 else None
    print(fitted(notes or written(commits(previous))))


if __name__ == "__main__":
    main(sys.argv[1:])
