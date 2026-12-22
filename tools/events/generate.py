#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Writes the table of the game's street events the code reads from events.tsv.

    python tools/events/generate.py            write the table
    python tools/events/generate.py --check    exits 1 when it is not what this writes
"""

from __future__ import annotations

import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SOURCE = HERE / "events.tsv"
GAME_TABLE = ROOT / "crates" / "romevi-game" / "src" / "script" / "event_table.rs"

COLUMNS = 6
KINDS = {
    "crimes": "Crimes",
    "encounters": "Encounters",
    "police": "Police",
    "robberies": "Robberies",
    "activities": "Activities",
}
STATES = {"on": "true", "held": "false"}
ROLES = {"event": "Event", "helper": "Helper"}
WHY = {"untried", "time", "scene", "partner", "objectives", "shop", "robbery", "long", "activity"}
MASK = 0xFFFFFFFF

HEADER = """// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events and activities this build has, by program hash. Written by
//! `tools/events/generate.py` from `tools/events/events.tsv`: do not edit.

use super::events::{Kind, Program, Role, row};

/// Every program of the table, in the order of its hash.
#[rustfmt::skip]
"""


def name_hash(name: str) -> int:
    """The game's hash of a program's name."""
    value = 0
    for byte in name.lower().encode("ascii"):
        value = (value + byte) & MASK
        value = (value + (value << 10)) & MASK
        value ^= value >> 6
    value = (value + (value << 3)) & MASK
    value ^= value >> 11
    return (value + (value << 15)) & MASK


def rows() -> list[tuple[int, str, str, str, str]]:
    """The checked rows of events.tsv, in the order of the hash."""
    found = {}
    for number, line in enumerate(SOURCE.read_text(encoding="utf-8").splitlines(), 1):
        if not line or line.startswith("#"):
            continue
        columns = line.split("\t")
        if len(columns) != COLUMNS:
            sys.exit(f"events.tsv:{number}: {COLUMNS} columns, not {len(columns)}")
        text, name, kind, state, role, why = columns
        value = int(text, 16)
        if name_hash(name) != value:
            sys.exit(f"events.tsv:{number}: {name} hashes to {name_hash(name):08X}, not {text}")
        if kind not in KINDS or state not in STATES or role not in ROLES:
            sys.exit(f"events.tsv:{number}: an unknown kind, state or role")
        if (state == "held") != (why in WHY) or (state == "on" and why):
            sys.exit(f"events.tsv:{number}: a held row says why, one that is on does not")
        if value in found:
            sys.exit(f"events.tsv:{number}: {name} is there twice")
        found[value] = (value, name, kind, state, role)
    return [found[value] for value in sorted(found)]


def game_table(programs: list[tuple[int, str, str, str, str]]) -> str:
    lines = [f"pub const PROGRAMS: [Program; {len(programs)}] = [\n"]
    for value, name, kind, state, role in programs:
        digits = f"0x{value >> 16:04X}_{value & 0xFFFF:04X}"
        lines.append(
            f'    row({digits}, "{name}", Kind::{KINDS[kind]}, Role::{ROLES[role]}, {STATES[state]}),\n'
        )
    return HEADER + "".join(lines) + "];\n"


def main() -> int:
    text = game_table(rows())
    if "--check" in sys.argv[1:]:
        if GAME_TABLE.read_text(encoding="utf-8") != text:
            print("event_table.rs is not what tools/events/generate.py writes: run it")
            return 1
        print("event_table.rs: ok")
        return 0
    GAME_TABLE.write_text(text, encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
