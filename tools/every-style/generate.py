#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Build the character screen's lists of every style, and the game side's tables, from
ExtendedShops' tables of the game's styles.

    python tools/every-style/generate.py <ExtendedShops checkout>

ExtendedShops (https://github.com/iMex6K/ExtendedShops, GPL-3.0) reads the game's own files
(build 1.0.2.1: the character kit files, the kit store, the item database) into tables. This reads
those tables and writes, into the GPL paths that carry its notice:

- builtin/resources/character/every_style/styles.lua: every style of each part of the screen that
  the character screen's own lists (looks.lua) do not have, identical copies folded, and the body
  each style was made for;
- crates/romevi-game/src/every_style/data/kit_models.txt: which street person's outfit brings
  each style into the game's kit store;
- crates/romevi-game/src/every_style/data/rig_pairs.txt: a style's 3D model made for one body and
  the same model made for the other.

Only the tables made from the game's files are read: nothing of the tables ExtendedShops took from
other projects (`appearance_items.hpp`, `virtual_hair.hpp`, `virtual_styles.hpp`).
"""

import csv
import re
import sys
from collections import OrderedDict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LOOKS = ROOT / "builtin/resources/character/looks.lua"
STYLES = ROOT / "builtin/resources/character/every_style/styles.lua"
DATA = ROOT / "crates/romevi-game/src/every_style/data"

# A style's kit category (the game names each by the hash of a word) -> the screen's part.
# Named: the hash is the word's (hair, beardcolor, tattoohandlt ...). The tattoo zones the
# character screen already had come from where its own lists put the game's tattoos.
CATEGORY_PART = {
    0x864B03AE: "hair",  # hair
    0x83BC550A: "haircolor",  # haircolor
    0x7C50AD43: "brows",  # brows
    0x0242A48F: "brows",  # makeupbrows
    0xBC5D1108: "browscolor",  # browscolor
    0x44D2709F: "beard",  # beard
    0x1A19EE85: "beard",  # mustache
    0x435C1AA9: "beardcolor",  # beardcolor
    0x9B1A6338: "beardcolor",  # mustachecolor
    0x9F7CE58F: "lips",  # makeuplipstick
    0x424F80A0: "liner",  # makeupeyeliner
    0x8CBFFD53: "shadow",  # makeupeyeshadow
    0x83973CBA: "blush",  # makeupblush
    0x1B2AE76C: "piercings",  # piercings
    0xB1B19590: "grills",  # teethaccs
    0xB7F3ECA1: "nails",  # fingernails
    0xC9469A2B: "toenails",  # toenails
    0x61CBF41F: "tattoohead",  # tattooface
    0xF97FA983: "tattoohead",  # tattooforehead
    0x419601B4: "tattoohead",  # tattoofaceforehead
    0xD9BEBEF6: "tattoohead",  # tattoofacechin
    0xEC45046E: "tattoohead",  # tattoofacebrowlt
    0x12926679: "tattooneck",
    0x44EB5200: "tattooneck",
    0x399FB475: "tattooneck",
    0xD24982FD: "tattooneck",
    0x42266C96: "tattooneck",  # tattoocollarfull
    0x2E3FF261: "tattooleft",
    0x822A4D8C: "tattooleft",  # tattooarmshoulderlt
    0x089B9D09: "tattooright",
    0xB249C93B: "tattooright",  # tattooarmshoulderrt
    0x1509EAFF: "tattoohandl",  # tattoohandlt
    0x8111ACBD: "tattoohandl",  # tattoohandfingerslt
    0x97D58B97: "tattoohandl",  # tattoowristlt
    0xB28D1F1A: "tattoohandr",  # tattoohandrt
    0xD75A045F: "tattoohandr",  # tattoohandfingersrt
    0xB3024C9F: "tattoohandr",  # tattoowristrt
    0x16AF092E: "tattoochest",
    0x68A2BD50: "tattoochest",
    0xD37F7931: "tattoochest",
    0x399A9C28: "tattoochest",  # tattoostomach
    0x69DABB8B: "tattoochest",  # tattoochestfull
    0x13090C0C: "tattooback",
    0x980C20E1: "tattooback",
    0x0C401BC2: "tattooback",
    0x0D9B4BC4: "tattooback",
    0x0D1F1B4D: "tattooback",  # tattoobackfull
    0xA87A2E0F: "tattooside",  # tattooribslt
    0x302A6AD5: "tattooside",  # tattooribsrt
    0xD5CF893B: "tattooside",  # tattootorsort
    0x1F5890A9: "tattooside",  # tattoohiplt
    0x413DA039: "tattoolegl",
    0x75EB5122: "tattoolegl",  # tattoolegsleevelt
    0xF13CC158: "tattoolegl",  # tattoofeetlt
    0x509345D4: "tattoolegr",
    0x012A53DE: "tattoolegr",  # tattoolegsleevert
}
# Every other category with a tattoo position in the game's data is a tattoo of a zone not named:
# its own part. Every other category left is a style of no part the screen names.
MORE_TATTOOS = "tattoomore"
MORE_STYLES = "extras"
# The parts whose look is all in the kit's data, so kits with identical data look the same and
# only the first is listed. A tattoo's or make-up's look is picked by the kit's name, and the
# piercings come in sets with the same data: those are all kept.
FOLDED = {"hair", "haircolor", "brows", "browscolor", "beard", "beardcolor"}
# The game's own style items (the story characters' shops), by the shops' kind.
SHOP_KIND_PART = {
    "hairstyles": "hair",
    "hair colours": "haircolor",
    "facial hair": "beard",
    "nails": "nails",
    "grillz": "grills",
    "piercings": "piercings",
}
SHOP_TATTOOS = "tattoos"
# The parts in the order styles.lua lists them.
PARTS = [
    "hair", "haircolor", "brows", "browscolor", "beard", "beardcolor", "lips", "liner", "shadow",
    "blush", "piercings", "grills", "nails", "toenails", "tattoohead", "tattooneck", "tattooleft",
    "tattooright", "tattoohandl", "tattoohandr", "tattoochest", "tattooback", "tattooside",
    "tattoolegl", "tattoolegr", MORE_TATTOOS, MORE_STYLES,
]
# The body a 3D model was made for, as ExtendedShops numbers it.
RIG_FEMALE, RIG_MALE = 1, 2
HEX = r"0x([0-9A-F]+)u?(?:ll)?"


def pairs(text, width):
    """Every `{0x..., 0x...}` pair of a table."""
    return [(int(a, 16), int(b, 16)) for a, b in re.findall(r"\{" + HEX + r", " + HEX + r"[,}]", text)]


def table(text, name):
    """The body of the C++ array `name`."""
    return text.split(f"{name}[] = {{", 1)[1].split("};", 1)[0]


def read(es):
    gen = es / "src/generated"
    out = {}
    out["category"] = dict(pairs((gen / "npc_kit_categories.hpp").read_text(), 2))
    models = (gen / "npc_kit_models.hpp").read_text()
    kits = [int(k, 16) for k in re.findall(HEX, table(models, "kNpcModelKits"))]
    out["models"] = [
        (int(model, 16), int(first), int(count))
        for model, first, count in re.findall(
            r"\{0x([0-9A-F]{16})ull, \"[^\"]+\", (\d+), (\d+)", table(models, "kNpcKitModels")
        )
    ]
    out["model_kits"] = kits
    poses = (gen / "tattoo_poses.hpp").read_text()
    out["category_pose"] = dict(pairs(table(poses, "kTattooCategoryPositions"), 2))
    out["item_pose"] = dict(pairs(table(poses, "kTattooItemPositions"), 2))
    rigs = (gen / "style_rigs.hpp").read_text()
    out["rig"] = {int(k, 16): int(r) for k, r in re.findall(r"\{0x([0-9A-F]{8})u, (\d)\}", rigs)}
    identical = (gen / "identical_styles.hpp").read_text()
    out["identical"] = {
        int(k, 16): (int(g), int(item, 16))
        for k, g, item in re.findall(r"\{0x([0-9A-F]{8})u, (\d+), 0x([0-9A-F]{8})u,", identical)
    }
    hair = (gen / "hair_duplicates.hpp").read_text()
    out["hair_group"] = {
        int(k, 16): int(g) for k, g in re.findall(r"\{0x([0-9A-F]{8})u, (\d+), (?:true|false)\}", hair)
    }
    rig_pairs = (gen / "rig_pairs.hpp").read_text()
    out["rig_pairs"] = [
        (int(a, 16), int(b, 16), int(r), note.strip())
        for a, b, r, note in re.findall(
            r"\{0x([0-9A-F]{16})ull, 0x([0-9A-F]{16})ull, (\d)\}, //(.*)", rig_pairs
        )
    ]
    families = (gen / "hair_colour_families.hpp").read_text()
    out["family"] = {int(k, 16): int(f) for k, f in re.findall(r"\{0x([0-9A-F]{8})u, (\d)\}", families)}
    with open(es / "docs/styles/shop_items.csv", encoding="utf-8") as items:
        out["shop"] = [(int(row["item"], 16), row["kind"]) for row in csv.DictReader(items)]
    return out


def looks_parts():
    """The character screen's own lists: body -> part -> kits."""
    text = LOOKS.read_text()
    male, female = text.split("\n    f = {", 1)
    out = {}
    for body, block in (("m", male), ("f", female)):
        out[body] = {}
        for part, items in re.findall(r"(?m)^\s+(\w+) = \{ (.*?) \},?$", block):
            out[body][part] = [int(h, 16) for h in re.findall(r"0x([0-9A-F]{8})\b", items)]
    return out


def zone_of_pose(data):
    """A tattoo position -> the part whose categories mostly have it."""
    zone = {}
    for category, pose in data["category_pose"].items():
        part = CATEGORY_PART.get(category)
        if part and part.startswith("tattoo"):
            zone.setdefault(pose, part)
    return zone


def part_of_category(category, data):
    if category in CATEGORY_PART:
        return CATEGORY_PART[category]
    if category in data["category_pose"]:
        return MORE_TATTOOS
    return MORE_STYLES


def collect(data, own):
    """part -> kits in order: the game's items first, then the street people's styles."""
    lists = OrderedDict((part, []) for part in PARTS)
    zones = zone_of_pose(data)
    for item, kind in data["shop"]:
        if kind in SHOP_KIND_PART:
            lists[SHOP_KIND_PART[kind]].append(item)
        elif kind == SHOP_TATTOOS:
            lists[zones.get(data["item_pose"].get(item), MORE_TATTOOS)].append(item)
    hair_group = data["hair_group"]
    street = sorted(
        data["category"].items(),
        key=lambda kit_category: (hair_group.get(kit_category[0], 1 << 30), kit_category[0]),
    )
    for kit, category in street:
        lists[part_of_category(category, data)].append(kit)
    out = OrderedDict()
    for part, kits in lists.items():
        seen_groups, kept = set(), []
        for kit in kits:
            group = data["identical"].get(kit)
            if part in FOLDED and group:
                if group[0] in seen_groups:
                    continue
                seen_groups.add(group[0])
            if kit not in own and kit not in kept:
                kept.append(kit)
        out[part] = kept
    return out


def lua_list(kits, indent):
    lines, line = [], []
    for kit in kits:
        line.append(f"0x{kit:08X}")
        if len(line) == 8:
            lines.append(indent + ", ".join(line) + ",")
            line = []
    if line:
        lines.append(indent + ", ".join(line) + ",")
    return "\n".join(lines)


def write_styles(lists, data, own):
    every = set(own)
    for kits in lists.values():
        every.update(kits)
    male = sorted(k for k, r in data["rig"].items() if r == RIG_MALE and k in every)
    female = sorted(k for k, r in data["rig"].items() if r == RIG_FEMALE and k in every)
    body = [HEADER_LUA]
    body.append("EveryStyle = {\n    parts = {")
    for part, kits in lists.items():
        body.append(f"        {part} = {{")
        if kits:
            body.append(lua_list(kits, "            "))
        body.append("        },")
    body.append("    },")
    body.append("    -- The colour family of each hair colour above, one digit each in the same order (1 blonde,")
    body.append("    -- 2 brown, 3 black, 4 platinum, 5 bleach blonde, 6 red and fantasy, 7 other; ' ' not known).")
    families = "".join(str(data["family"].get(kit, " ")) for kit in lists["haircolor"])
    body.append(f"    haircolorFamilies = '{families}',")
    body.append("    -- The styles made for the male body (the man's 3D models) and for the female body.")
    body.append("    male = {")
    body.append(lua_list(male, "        "))
    body.append("    },")
    body.append("    female = {")
    body.append(lua_list(female, "        "))
    body.append("    },")
    body.append("}")
    STYLES.parent.mkdir(parents=True, exist_ok=True)
    STYLES.write_text("\n".join(body) + "\n", newline="\n")


def write_data(data):
    DATA.mkdir(parents=True, exist_ok=True)
    kits = data["model_kits"]
    lines = [HEADER_TXT.format(what="kit_models.txt", rows=KIT_MODELS_ROWS)]
    for model, first, count in data["models"]:
        group = " ".join(f"{kit:08X}" for kit in kits[first : first + count])
        lines.append(f"{model:016X} {group}")
    (DATA / "kit_models.txt").write_text("\n".join(lines) + "\n", newline="\n")
    lines = [HEADER_TXT.format(what="rig_pairs.txt", rows=RIG_PAIRS_ROWS)]
    for source, target, rig, note in data["rig_pairs"]:
        body = "female" if rig == RIG_FEMALE else "male"
        lines.append(f"{source:016X} {target:016X} {body} # {note}")
    (DATA / "rig_pairs.txt").write_text("\n".join(lines) + "\n", newline="\n")


HEADER_LUA = """-- SPDX-License-Identifier: GPL-3.0-or-later
-- ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit 1e21ca9e), Copyright (c) 2026
-- iMex6K, under the GNU General Public License version 3: made from its tables of the game's
-- styles (src/generated/npc_kit_categories.hpp, npc_kit_models.hpp, identical_styles.hpp,
-- hair_duplicates.hpp, hair_colour_families.hpp, tattoo_poses.hpp, style_rigs.hpp;
-- docs/styles/shop_items.csv).
-- Changed by the ROME VI contributors, 2026: sorted into the character screen's parts.
--
-- GENERATED by tools/every-style/generate.py: do not edit. Every style of the game for each part
-- of the character screen that its own lists (looks.lua) do not have: the game's items first,
-- then the street people's styles, hairstyles of one 3D model side by side; of styles whose data
-- is identical (hair, beards, brows and their colours), only the first."""

HEADER_TXT = """# GENERATED by tools/every-style/generate.py: do not edit.
# ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit 1e21ca9e), Copyright (c) 2026
# iMex6K, under the GNU General Public License version 3: from its tables.
# Changed by the ROME VI contributors, 2026.
# {what}: {rows}"""
KIT_MODELS_ROWS = (
    "one street person's model a line (its 64-bit key, hex), then the styles (kit hashes) its "
    "first outfit brings into the game's kit store; each style is on one line only"
)
RIG_PAIRS_ROWS = (
    "a 3D model made for one body, the same model for the other, and the body the second is "
    "for (female or male); the file names after the #"
)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    data = read(Path(sys.argv[1]))
    looks = looks_parts()
    own = set()
    for parts in looks.values():
        for kits in parts.values():
            own.update(kits)
    lists = collect(data, own)
    write_styles(lists, data, own)
    write_data(data)
    for part, kits in lists.items():
        print(f"{part}: {len(kits)}")


if __name__ == "__main__":
    main()
