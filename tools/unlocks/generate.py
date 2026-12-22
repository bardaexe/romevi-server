#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Build the table of which kind of thing each of the game's unlock ids stands for.

    python tools/unlocks/generate.py <catalog.json>           write the table, print the counts
    python tools/unlocks/generate.py <catalog.json> --check   exit 1 when the table in the
                                                              repository is not what it writes

The catalog is the docs site's (romevi-docs, content/catalog/catalog.json). The table is
crates/romevi-natives/data/unlock-kinds.bin: one record of 5 bytes per id, sorted by id (the id
as a little-endian u32, then the number of its kind, KINDS below, the order of `unlocks::Kind`).
Only hashes go into it, never a name.

The catalog does not list every item the game has an unlock for. The others are in
more-items.txt beside this file, by the game's own names, and get their kind from their name
(NAMED_KINDS).

An unlock id is the 32-bit JOAAT of an item's name. A vehicle part is asked about by its shop
item (`Item`, a vehiclemod_ name), not by its part key; a part whose shop item is not known is
left out. So is what a player gets only by buying an edition of the game or ordering it early
(`edition_ids`): that is not earned by playing, and stays as the game has it. An id that would
be two kinds is an error.
"""

from __future__ import annotations

import argparse
import json
import re
import struct
import sys
from collections import Counter
from pathlib import Path

TABLE = Path(__file__).resolve().parents[2] / "crates/romevi-natives/data/unlock-kinds.bin"
MORE_ITEMS = Path(__file__).resolve().parent / "more-items.txt"
RECORD = struct.Struct("<IB")

KINDS = (
    "unlock_weapons",
    "unlock_weapon_attachments",
    "unlock_weapon_skins",
    "unlock_vehicle_parts",
    "unlock_vehicle_liveries",
    "unlock_vehicle_wheels",
    "unlock_vehicle_paints",
    "unlock_clothing",
    "unlock_hair",
    "unlock_makeup",
    "unlock_tattoos",
)

EDITION_WORDS = re.compile(r"(?:^|_)(?:bonus|se)(?:_|$)")
"""The words that mark an item of a paid edition or an early order (weaponkit_..._bonus_...,
costume_s01_bonus_se_..., ..._probuild_retro_se)."""
EDITION_TATTOOS = tuple(
    f"cosmetic_{series}s01_tattoo_award_se_{number:03}_001"
    for series in ("", "tpr_")
    for number in range(1, 7)
)
"""The edition's tattoos by the game's names: the catalog knows them by their hash alone."""

WEAPON_SKIN_CLASS = re.compile(r"^(?:decoration|pattern|patternlayout|material_.*)$")
"""Not the red dot of a sight (material_opticreticle): that too is only a look."""

# Slots by the hash of their name where the name is not known; what their parts are called says
# what they are.
LIVERY_SLOTS = {"livery", "slot 0x46268FEE"}  # the second one: <model>_livery_lyr2_<name>
WHEEL_SLOTS = {
    "rims",
    "wheels",
    "spare_wheels",
    "tyres",
    "tyre_presets",
    "slot 0x39D5E253",  # cmn_statmod_rim_size_<n>
}
PAINT_SLOTS = {
    "slot 0x1713BFAF",  # cmn_respray_brake_caliper_<colour>
    "slot 0xE3BFB1AC",  # cmn_mf_wheel_colway_<colour>
    "slot 0x69916BD7",  # cmn_mf_wheel_paint_type_<finish>
    "slot 0x9377C44B",  # cmn_mf_wheel_layout_<where the colour goes>
    "slot 0x7E462AEC",  # cmn_mf_int_colourway_<colour>
    "slot 0xFEE28844",  # cmn_mf_int_layout_trim_<material>
}
PAINT_PREFIX = "respray_"

STYLE_KINDS = {
    "Hair": "unlock_hair",
    "Hair colours": "unlock_hair",
    "Facial hair": "unlock_hair",
    "Facial hair colours": "unlock_hair",
    "Eyebrows": "unlock_hair",
    "Eyebrow colours": "unlock_hair",
    "Make-up": "unlock_makeup",
    "Tattoos": "unlock_tattoos",
}


NAMED_KINDS = tuple(
    (re.compile(pattern), kind)
    for pattern, kind in (
        (r"^weapon(?:spec|kit)_", "unlock_weapons"),
        (r"^weaponmod_", "unlock_weapon_attachments"),
        (r"^weapondeco_", "unlock_weapon_skins"),
        (r"^vehiclemod_.*livery_", "unlock_vehicle_liveries"),
        (r"^vehiclemod_(?:rim|tyre_preset|cmn_sidewall_sticker)_", "unlock_vehicle_wheels"),
        (r"^vehiclemod_cmn_(?:mf|respray|bodyshell)_", "unlock_vehicle_paints"),
        (r"^vehiclemod_", "unlock_vehicle_parts"),
        (r"^garmentset_", "unlock_clothing"),
        (r"^groom(?:set|color)?_", "unlock_hair"),
        (r"^cosmetic_mpr_", "unlock_makeup"),
        (r"^cosmetic_", "unlock_tattoos"),
    )
)
"""The kind of an item by its name: the first pattern that fits."""


def joaat(name: str) -> int:
    """The game's 32-bit name hash."""
    value = 0
    for byte in name.lower().encode("ascii"):
        value = (value + byte) & 0xFFFFFFFF
        value = (value + (value << 10)) & 0xFFFFFFFF
        value ^= value >> 6
    value = (value + (value << 3)) & 0xFFFFFFFF
    value ^= value >> 11
    return (value + (value << 15)) & 0xFFFFFFFF


def attachment_kind(entry: dict) -> str:
    if entry["class"] == "kit":
        return "unlock_weapons"
    if WEAPON_SKIN_CLASS.match(entry["class"]):
        return "unlock_weapon_skins"
    return "unlock_weapon_attachments"


def part_kind(slot: str) -> str:
    if slot in LIVERY_SLOTS:
        return "unlock_vehicle_liveries"
    if slot in WHEEL_SLOTS:
        return "unlock_vehicle_wheels"
    if slot in PAINT_SLOTS or slot.startswith(PAINT_PREFIX):
        return "unlock_vehicle_paints"
    return "unlock_vehicle_parts"


def named_kind(name: str) -> str:
    for pattern, kind in NAMED_KINDS:
        if pattern.match(name):
            return kind
    sys.exit(f"{name}: no kind for a name like this")


def more_items(text: str) -> list[str]:
    """The names in more-items.txt: one a line, `#` starts a comment."""
    return [line for line in text.splitlines() if line and not line.startswith("#")]


def rows(catalog: dict, more: list[str]):
    """(id, kind, name) of every item of the catalog that has an unlock id, then of `more`."""
    for entry in catalog["weapon_specs"]:
        yield int(entry["hash"], 16), "unlock_weapons", entry["name"]
    for entry in catalog["weapon_attachments"]:
        yield int(entry["hash"], 16), attachment_kind(entry), entry["name"]
    for entry in catalog["vehicle_parts"]:
        item = entry["stats"].get("Item")
        if item:
            yield joaat(item), part_kind(entry["class"]), item
    for entry in catalog["clothing"]:
        yield int(entry["hash"], 16), "unlock_clothing", entry["name"]
    for entry in catalog["styles"]:
        yield int(entry["hash"], 16), STYLE_KINDS[entry["class"]], entry["name"]
    for name in more:
        yield joaat(name), named_kind(name), name


def key(name_or_hash: str) -> int:
    """The id of an item the catalog gives by its name, or by `0x...` where that is not known."""
    return int(name_or_hash, 16) if name_or_hash.startswith("0x") else joaat(name_or_hash)


def edition_ids(catalog: dict, more: list[str]) -> set[int]:
    """The ids of what comes with a paid edition or an early order: the items whose name says so,
    the edition's tattoos, and the garments no costume but the editions' is made of."""
    named = {
        unlock_id for unlock_id, _, name in rows(catalog, more) if name and EDITION_WORDS.search(name)
    }
    theirs: set[int] = set()
    others: set[int] = set()
    for costume in catalog["clothing"]:
        garments = {key(garment) for garment in costume["stats"].get("Elements", ())}
        (theirs if int(costume["hash"], 16) in named else others).update(garments)
    return named | {joaat(name) for name in EDITION_TATTOOS} | (theirs - others)


def kinds_by_id(catalog: dict, more: list[str]) -> dict[int, str]:
    """The kind of every id. Exits, saying which, when an id would be two kinds."""
    table: dict[int, str] = {}
    clashes = []
    editions = edition_ids(catalog, more)
    for unlock_id, kind, name in rows(catalog, more):
        if unlock_id in editions:
            continue
        if table.setdefault(unlock_id, kind) != kind:
            clashes.append(f"0x{unlock_id:08X} ({name}): {table[unlock_id]} and {kind}")
    if clashes:
        sys.exit("one id, two kinds:\n" + "\n".join(clashes))
    return table


def encode(table: dict[int, str]) -> bytes:
    return b"".join(RECORD.pack(key, KINDS.index(kind)) for key, kind in sorted(table.items()))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("catalog", type=Path)
    parser.add_argument("--check", action="store_true")
    arguments = parser.parse_args()
    table = kinds_by_id(
        json.loads(arguments.catalog.read_text(encoding="utf-8")),
        more_items(MORE_ITEMS.read_text(encoding="utf-8")),
    )
    counts = Counter(table.values())
    for kind in KINDS:
        print(f"{kind}: {counts[kind]}")
    print(f"in all: {len(table)}")
    encoded = encode(table)
    if arguments.check:
        same = TABLE.is_file() and TABLE.read_bytes() == encoded
        print("the table is the catalog's" if same else "the table is NOT the catalog's: generate it")
        return 0 if same else 1
    TABLE.write_bytes(encoded)
    return 0


if __name__ == "__main__":
    sys.exit(main())
