#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Writes the tables of the game's street events the code reads from events.tsv: the game's
(crates/romevi-game) and the server's (crates/romevi-server).

    python tools/events/generate.py            write the tables
    python tools/events/generate.py --check    exits 1 when one is not what this writes
"""

from __future__ import annotations

import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SOURCE = HERE / "events.tsv"
GAME_TABLE = ROOT / "crates" / "romevi-game" / "src" / "script" / "event_table.rs"
SERVER_TABLE = ROOT / "crates" / "romevi-server" / "src" / "world" / "events" / "table.rs"

COLUMNS = 6
KINDS = {
    "crimes": "Crimes",
    "encounters": "Encounters",
    "police": "Police",
    "robberies": "Robberies",
    "activities": "Activities",
}
STATES = {"on", "held"}
# A held row with this reason may be tried with the development probe.
TRIAL = "untried"
ROLES = {"event": "Event", "helper": "Helper"}
WHY = {"untried", "time", "scene", "partner", "objectives", "shop", "robbery", "long", "activity"}
MASK = 0xFFFFFFFF

GAME_HEADER = """// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events and activities this build has, by program hash. Written by
//! `tools/events/generate.py` from `tools/events/events.tsv`: do not edit.

use super::events::{Kind, Program, Role, State, row};

/// Every program of the table, in the order of its hash.
#[rustfmt::skip]
"""


SERVER_HEADER = """// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events and activities the server knows, by program hash. Written by
//! `tools/events/generate.py` from `tools/events/events.tsv`: do not edit.

use super::programs::{Kind, Program, State, row};

/// Every event of the table, in the order of its hash: helpers, which only an event starts, are
/// not among them.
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
        shown = "Trial" if why == TRIAL else state.capitalize()
        found[value] = (value, name, kind, shown, role)
    return [found[value] for value in sorted(found)]


def game_table(programs: list[tuple[int, str, str, str, str]]) -> str:
    lines = [f"pub const PROGRAMS: [Program; {len(programs)}] = [\n"]
    for value, name, kind, state, role in programs:
        digits = f"0x{value >> 16:04X}_{value & 0xFFFF:04X}"
        lines.append(
            f'    row({digits}, "{name}", Kind::{KINDS[kind]}, Role::{ROLES[role]}, State::{state}),\n'
        )
    return GAME_HEADER + "".join(lines) + "];\n"


def server_table(programs: list[tuple[int, str, str, str, str]]) -> str:
    events = [program for program in programs if program[4] == "event"]
    lines = [f"pub(super) static PROGRAMS: [Program; {len(events)}] = [\n"]
    for value, name, kind, state, _ in events:
        digits = f"0x{value >> 16:04X}_{value & 0xFFFF:04X}"
        lines.append(f'    row({digits}, "{name}", Kind::{KINDS[kind]}, State::{state}),\n')
    return SERVER_HEADER + "".join(lines) + "];\n"


def main() -> int:
    programs = rows()
    tables = {GAME_TABLE: game_table(programs), SERVER_TABLE: server_table(programs)}
    if "--check" in sys.argv[1:]:
        for path, text in tables.items():
            if path.read_text(encoding="utf-8") != text:
                print(f"{path.name} is not what tools/events/generate.py writes: run it")
                return 1
        print("the tables of the street events: ok")
        return 0
    for path, text in tables.items():
        path.write_text(text, encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
