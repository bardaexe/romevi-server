#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Make the server's explosion table from the game catalog's explosions.

    python tools/natives/explosions.py <romevi-docs>/content/catalog/catalog.json [--check]

The catalog's explosions are read from the game's own explosion definitions, by the game's
numbers. This turns them into crates/romevi-server/src/world/blasts/table.rs, so that the pages and
the server say the same:

- Damage is the game's, of a health of 200, as points of a 100-point bar, at most a whole bar.
  `inner` is how far that whole bar reaches; from there it falls in a straight line to the edge's.
- An explosion that hurts while it lasts has an amount a moment in the game's data, and the
  server hurts once: such a type takes a small amount of ours (LASTING_LEAST to LASTING_MOST).
- Which types leave a fire is ours too, by what the type is. A type without a name leaves none: the
  games report the fires they see.
"""

import argparse
import json
import sys
from pathlib import Path

TABLE = Path(__file__).resolve().parents[2] / "crates/romevi-server/src/world/blasts/table.rs"

GAME_HEALTH = 200.0
"""The health the game's damage numbers are of: a player's usual maximum."""
WHOLE_BAR = 100.0
"""The points of a health bar, and the most a type does by itself."""
LASTING_LEAST = 5.0
"""Points of a type that hurts a little each moment (steam, gas)."""
LASTING_MOST = 20.0
"""The most points of a type that hurts while it lasts (a jet of flame)."""
BURNING = {
    "MOLOTOV", "MOLOTOV_VOLATILE", "HI_OCTANE", "CAR", "PLANE", "PETROL_PUMP", "DIR_FLAME", "BOAT", "GAS_CANISTER", "TRAIN",
    "DIR_FLAME_EXPLODE", "DIR_GAS_CANISTER", "TANKER", "GAS_CANISTER_SMALL", "GAS_CANISTER_MEDIUM", "GAS_CANISTER_LARGE",
    "PETROL_CAN", "TRUCK", "GAS_BARREL", "HELI",
}  # fmt: skip
"""The types that leave a fire where they went off."""

HEADER = """\
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's explosion types by number, as `tools/natives/explosions.py` made them from the game
//! catalog. Not edited by hand.
use super::kinds::{Kind, kind};

/// Damage, its edge's, inner radius, radius, and whether it leaves a fire, by type number.
"""


def row(entry):
    """(damage, damage at the edge, inner radius, radius, burns) of a type."""
    stats = entry["stats"]
    centre, edge = (stats[key] * WHOLE_BAR / GAME_HEALTH for key in ("Damage at the centre", "Damage at the edge"))
    radius = stats["Radius (m)"]
    burns = (entry["name"] or "").removeprefix("EXP_TAG_") in BURNING
    if stats["Damages while it lasts"] == "Yes" and centre > 0:
        return min(max(centre, LASTING_LEAST), LASTING_MOST), 0.0, 0.0, radius, burns
    edge = min(edge, centre, WHOLE_BAR)
    inner = radius * (centre - WHOLE_BAR) / (centre - edge) if centre > WHOLE_BAR else 0.0
    return min(centre, WHOLE_BAR), edge, inner, radius, burns


def rust_float(value):
    text = f"{value:.2f}".rstrip("0")
    return text + "0" if text.endswith(".") else text


def table(entries):
    numbers = [entry["stats"]["Number"] for entry in entries]
    if numbers != list(range(len(entries))):
        raise SystemExit("the catalog's explosions are not numbered from 0 without a gap")
    lines = [f"pub(super) const TABLE: [Kind; {len(entries)}] = ["]
    for entry in entries:
        name = entry["name"].removeprefix("EXP_TAG_").lower().replace("_", " ") if entry["name"] else "no known name"
        values = ", ".join([*map(rust_float, row(entry)[:-1]), str(row(entry)[-1]).lower()])
        lines += [f"    // {entry['stats']['Number']}: {name}", f"    kind({values}),"]
    return HEADER + "\n".join([*lines, "];", ""])


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("catalog", type=Path)
    parser.add_argument("--check", action="store_true", help="only say whether the table is what the catalog makes")
    args = parser.parse_args()
    text = table(json.loads(args.catalog.read_text(encoding="utf-8"))["explosions"])
    if args.check:
        if TABLE.read_text(encoding="utf-8") != text:
            sys.exit("table.rs is not what the catalog makes: run tools/natives/explosions.py")
        return
    TABLE.write_text(text, encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
