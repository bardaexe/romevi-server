#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Build ROME VI's table of the game's script natives and its reference pages.

    python tools/natives/generate.py --nova <nova-america checkout>
        [--vise <VISE profiles/natives.1.0.2.1.json>] [--hashdb <gta6-hash-database data/natives/natives.tsv>]
        [--note "VISE=<commit>" ...]

Writes crates/romevi-natives/data/natives.tsv (what the server and the game both read) and
docs/natives/ (one page a namespace). Nothing else is read or downloaded; see NOTICE.md beside
this file for where each input comes from and under which licence.

One row a native, tab separated:

    hash  rva  namespace  name  confidence  return  parameters  aliases  flags  layout  [pools]

- hash: the native's 64-bit id; rva: its handler's offset in the game image (build 1.0.2.1).
- name: the best name known, `_0x<hash>` when nobody has named it. A leading `_` marks a name
  somebody proposed without proof.
- confidence: how the name is known (the source's own word), prefixed with the source when it
  is not the primary table: `vise:named`, `vise:proposed`.
- return: `Type` or `Type/cells` when it fills more result cells than its type usually does.
- parameters: `name:Type` separated by commas.
- aliases: other names for the same native, separated by commas.
- flags: `deny` for a native that must never be called (it crashes the game, writes through
  a pointer it is not given, or takes what a script cannot give, such as a script array);
  `framework-only` for a native resources may not call but ROME VI's framework calls itself
  with cells it lays out (the framework's raw path does not read the flag).
- layout: how pointer parameters' buffers are laid out, from layouts.tsv beside this file:
  `parameter=token,token` entries separated by `;` (tokens: `at8`, `in<hex>`, `ptr<hex>`,
  `size<hex>`, `class<hash>|<hash>`; crates/romevi-natives/src/layout.rs says what each means).
- pools: written only on rows that have entries. Which of the game's pools a parameter's handle
  is a slot of, from pools.tsv beside this file: `name=pool` entries separated by `;`, in
  parameter order. Pools: `handles`, `instances`, `interiors`, `texts`; a trailing `!` asks for
  a live handle (slot in use, generation equal), not only a slot inside the pool; `name+<hex>`
  names the dword at that offset of a pointer parameter's buffer.
  crates/romevi-natives/src/pools.rs says how the game checks them.

The sources are corrected by CORRECTIONS below, where this build's handlers were read and found
to take something else.
"""
import argparse
import csv
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BUILD = "1.0.2.1 (PE timestamp 1794606036)"
NAME = re.compile(r"^_?[A-Z0-9][A-Z0-9_]*$")
UNNAMED = re.compile(r"^_?0[xX][0-9A-Fa-f]{16}$")
# How many result cells each kind of value fills.
TWO_CELLS = {"Entity", "Ped", "Vehicle", "Object", "Pickup", "Vector3"}


# What the sources have wrong, by hash, read from this build's handlers: parameters replaced (as
# many cells as before) and natives refused. An outfit item is one 64-bit value, the item's key in
# the low 32 bits and its state in the high 32 (`base`, 0x44E21C90, for most garments); the
# handlers pass it on whole, as data, never as an address.
CORRECTIONS = {
    # _INSERT_OUTFIT_COLLECTION_ITEM: `mov rdx, [args + 8]`, the whole cell.
    0x702229C7017811F7: {"parameters": [("collection", "int"), ("item", "Hash64")]},
    # _UPDATE_OUTFIT_COLLECTION_ITEM: the same.
    0xE06C2F161AC98A65: {"parameters": [("collection", "int"), ("item", "Hash64")]},
    # _FORCE_APPLY_OUTFIT_FROM_COLLECTION_TO_PED: the outfit is a whole cell (0 for none).
    0x445E49C55E96BD9E: {
        "parameters": [("collection", "int"), ("outfit", "Hash64"), ("ped", "Ped"), ("flags", "int")]
    },
    # _FORCE_APPLY_OUTFIT_AND_OVERRIDES_FROM_COLLECTION_TO_PED: the outfit and the two cells after
    # the ped are whole cells, each split into two 32-bit halves by its worker.
    0xE8D8030504D180D3: {
        "parameters": [
            ("collection", "int"),
            ("outfit", "Hash64"),
            ("ped", "Ped"),
            ("any3", "Hash64"),
            ("any4", "Hash64"),
            ("i5", "int"),
        ]
    },
    # _TRY_GET_LOCATION_AT_INDEX: its second argument is an address (`mov rdx, [args + 8]`), and
    # the worker writes the location's id there, one 32-bit value (`mov [r8], eax`).
    0x8C7E3B143C915291: {"parameters": [("index", "int"), ("location", "Hash*")]},
    # _REMOVE_CONFLICTING_OUTFIT_COLLECTION_ITEMS: its second argument is a script array, read
    # through; a number there faults while the game's native lock is held.
    0x24B7F84B4D189D25: {"deny": True},
    # An outfit request is a 12-byte id passed by value: a whole cell (its first 8 bytes) and the
    # low 32 bits of the next (its last 4). _GET_APPEARANCE_OF_OUTFIT_COLLECTION (`@3E84BB0` ->
    # `@3EB31A0`) writes it to the result cells as such: two numbers, given back as the request
    # and its part. The three that take it read `mov rax, [args]` and `mov edx, [args + 8]`
    # (`@3E89020`, `@3E8EEA0`; `@3E82A30` after the ped's two cells), never an address.
    0xAFA09F8BEEEE7FB7: {"parameters": [("collection", "int")], "returns": "Hash64/2"},
    0xFCB8DFE9665755DB: {"parameters": [("request", "Hash64"), ("requestPart", "int")]},
    0x73D9CF64D8561193: {"parameters": [("request", "Hash64"), ("requestPart", "int")]},
    0x33E80177B03DA5B6: {
        "parameters": [("ped", "Ped"), ("request", "Hash64"), ("requestPart", "int"), ("b3", "BOOL")]
    },
    # Blips, screen fades and passing through (docs/design/NATIVES-TRACED.md, "Blips, fades and
    # passing through"); the confidence `traced` is applied by hand after a regeneration.
    # _BLIP_OVERRIDE_COLOUR (`@44BC410` -> `@44F8A80` -> `@29E9CB0`): cell 0 the blip, cell 1 a
    # BOOL, cell 2 a dword written beside a set byte at the blip's override record `+0xA0`.
    0xB8122E322D15FD34: {"parameters": [("blip", "Blip"), ("override", "BOOL"), ("colour", "Hash")]},
    # _BLIP_SET_TEXT_BY_HASH (`@44BC690` -> `@20F47F0`): the blip and a text label's hash.
    0xDDBB343E2839E45E: {"parameters": [("blip", "Blip"), ("label", "Hash")]},
    # _BLIP_SET_TEXT (`@44BC6E0` -> `@44F85E0`): the blip and a whole cell, a script text object.
    0x6D506409F43F5177: {"parameters": [("blip", "Blip"), ("text", "Any")]},
    # _INITIATE_SCREEN_FADE_OUT (`@3CD38F0` -> `@3CE15F0`): dwords 0-4, a BOOL, dwords 6-7; the
    # first is the request's owner key, the second its duration in milliseconds.
    0xF9D89F596FC8A650: {
        "parameters": [
            ("owner", "Hash"),
            ("duration", "int"),
            ("i2", "int"),
            ("i3", "int"),
            ("i4", "int"),
            ("b5", "BOOL"),
            ("i6", "int"),
            ("kind", "int"),
        ]
    },
    # _REVOKE_SCREEN_FADE_OUT (`@3CD6350` -> `@3CDEE60`): the owner, the duration, the kind.
    0x4CEEDCC24AA10604: {"parameters": [("owner", "Hash"), ("duration", "int"), ("kind", "int")]},
    # _REMOVE_ALL_NO_COLLISION_ENTITIES (`@3C10990` -> `@3C2A170` -> `@3BE3B50`): the entity
    # whose no-collision list is emptied.
    0xFB9CDD3093F62E7C: {"parameters": [("entity", "Entity")]},
    # Appearance (docs/design/NATIVES-TRACED.md, "Appearance"); `traced` applied by hand.
    # _GET_KIT_CATEGORY (`@3E862D0` -> `@3EB11F0`): a dword, looked up in kit store 0
    # (`@65FB0(0, kit)`); the record's `+0x18`, 0 when the kit is not in the store.
    0xDD880D8F2B9452E2: {"parameters": [("kit", "Hash")], "returns": "Hash"},
    # _DOES_KIT_EXIST (`@3E83CF0` -> `@1A67880`): cell 0 read as a byte (`mov cl, [args]`), cell 1
    # a dword.
    0xE1E167B6AC1CD34E: {"parameters": [("store", "int"), ("kit", "Hash")]},
    # _REMOVE_OUTFIT_KIT_FROM_PED (`@3E8F1D0` -> `@3E99E20`): the ped, a dword kit, found in the
    # ped's model's kit store (`@2799490`, `@65FB0`) and taken off by the ped's id (`+0x9C`).
    0xD91AA37E72B91618: {"parameters": [("ped", "Ped"), ("kit", "Hash")]},
    # _GET_ITEMSLOT_KIT_FOR_PED (`@3E86040` -> `@3EB12B0`): the ped and a dword slot, through the
    # ped's component (`@50A16E0`, `@3997F50`); the record's `+8`, 0 for none.
    0x8822848B713C385E: {"parameters": [("ped", "Ped"), ("slot", "Hash")], "returns": "Hash"},
    # _IS_PED_WEARING_ITEM_IN_CATEGORY (`@3E8C160` -> `@3EA02F0` -> `@225380`): the ped and a dword
    # category; false for 0.
    0xEF6490AA6C162BBA: {"parameters": [("ped", "Ped"), ("category", "Hash")]},
    # The six below take a wait: a whole cell and a dword handed to `@1C17700` (or its twin
    # `@5DC2E70`), which looks the dword up in the running script thread's program and, when the
    # program has no such entry, calls `@12D1D40(0, 0)`: a read through a null pointer while a
    # global count is not zero. A resource cannot give a program's entry: refused.
    # _ADD_INVENTORY_ITEM_TO_PED (`@3E829C0` -> `@3EB9110`): the ped, a dword (refused at 0xFFFF,
    # as a collection is), then the wait.
    0xCB938A84ADA7AA53: {
        "parameters": [("ped", "Ped"), ("collection", "int"), ("wait", "Any"), ("waitSlot", "int")],
        "deny": True,
    },
    # _FETCH_OUTFIT_COLLECTION_KITS_ASYNC (`@3E840E0` -> `@3EB5E50`): the collection's load.
    0x7CB2C44217AD78A0: {
        "parameters": [("collection", "int"), ("wait", "Any"), ("waitSlot", "int")],
        "deny": True,
    },
    # _FILL_OUTFIT_COLLECTION_ASYNC (`@3E84140` -> `@3EB50E0`): cells 5 and 6 are the wait.
    0x28C06A9D385C0DAE: {
        "parameters": [
            ("collection", "int"),
            ("any1", "Any"),
            ("any2", "Any"),
            ("any3", "Any"),
            ("b4", "BOOL"),
            ("wait", "Any"),
            ("waitSlot", "int"),
        ],
        "deny": True,
    },
    # _REQUEST_OUTFIT_NAMED (`@3E8F720` -> `@3E97600`): cells 1 and 2 are the wait.
    0x9E4F889A82485E21: {
        "parameters": [("outfit", "Hash"), ("wait", "Any"), ("waitSlot", "int")],
        "deny": True,
    },
    # _REQUEST_OUTFIT_FOR_PED_FROM_KIT (`@3E8F570` -> `@3E98F10`): cells 4 and 5 are the wait.
    0xAAB1DA038E5C18C0: {
        "parameters": [("ped", "Ped"), ("i1", "int"), ("i2", "int"), ("wait", "Any"), ("waitSlot", "int")],
        "deny": True,
    },
    # _REQUEST_OUTFIT_FROM_MODEL (`@3E8F5E0` -> `@3E98E80` -> `@3E987A0`): cell 0 a whole cell
    # (what it holds is not traced), cells 2 and 3 the wait.
    0xF5232E6708E87849: {
        "parameters": [("any0", "Any"), ("i1", "int"), ("wait", "Any"), ("waitSlot", "int")],
        "deny": True,
    },
    # _SET_SHOW_MINIMAP_OVERRIDE (`@44C3CF0` -> `@44ED850`): one BOOL, stored as a byte at `+0x488`
    # of what `@178A960` returns. Whether true shows or hides needs the game.
    0xA1EA197B49682366: {"parameters": [("value", "BOOL")]},
    # Kit listings (docs/design/NATIVES-TRACED.md, "Appearance"); `traced` applied by hand. The
    # four refused below make or fill an array of the game's script machine (`@AEB590`), which a
    # resource cannot read; the first two also read the running program (`@4F61F00`,
    # `@4F61F30`) and its type table at `+0x248` with no null check, which faults with no game
    # script behind the call.
    # _GET_KIT_ENTRIES_FOR_MODEL (`@3E86340` -> `@3EB1030`): cell 0 the whole 64-bit model key;
    # returns a new script array of the model's outfits.
    0xE8BF3A800EA89901: {"parameters": [("modelKey", "Hash64")], "deny": True},
    # _GET_INCLUDED_KITS_FOR_MODEL (`@3E85BC0` -> `@3EB15A0`): a dword kit, a whole cell looked
    # up with it (`@DDDF80`, assumed the model), and a pointer that gets a script array.
    0x417DA746507A12C5: {
        "parameters": [("kit", "Hash"), ("modelKey", "Hash64"), ("array", "Any*")],
        "deny": True,
    },
    # _GET_ALL_TYPES_OF_KIT (`@3E84A90` -> `@3EB3320`): a dword kit and a pointer to a script
    # array it appends to (`[[pointer]+8]` read at once).
    0x1BA1123A4512B84D: {"parameters": [("kit", "Hash"), ("array", "Any*")], "deny": True},
    # _INVENTORY_GET_KIT_ITEM_DATA_AT_INDEX (`@3E8A7C0` -> `@3EA7890`): an inventory, an item
    # instance in it and an index, then a record of at least 0x48 bytes written through the
    # script machine's handle copy (`@1079700`).
    0x0328E842CB0780BF: {
        "parameters": [("inventory", "int"), ("instance", "int"), ("index", "int"), ("record", "Any*")],
        "deny": True,
    },
    # _GET_KIT_TYPE (`@3E863F0` -> `@3EB0F30` -> `@3E4B130`): a dword kit; 0 for kit 0 or a kit
    # not in store 0, else the first of the kit's types.
    0x8AF34C79C135154E: {"parameters": [("kit", "Hash")], "returns": "Hash"},
    # _IS_KIT_MANAGED (`@3E8BF10` -> `@3EA04C0`): a dword kit; false for kit 0 or a kit not in
    # store 0, else a yes or no of the kit's category (`[kit+0x18]` given to `@11D6060`).
    0xF56CB563EE229030: {"parameters": [("kit", "Hash")]},
    # Not corrected, as this table has no way to: _FORCE_APPLY_OUTFIT_FROM_COLLECTION_TO_PED
    # (`@3E84630` -> `@3EB3960` -> `@2772770`) does not dress the ped. It only reads the ped and
    # completes the collection for it (base outfits filled in, conflicts resolved); the proposed
    # name is misleading. Nor are _SET_ENTITY_GHOSTED (`@3C13AC0` -> `@5DAA970`), which sets or
    # clears one unknown flag bit of the entity and is no ghost switch, and
    # _SET_ENTITY_GHOSTED_FOR_TEAM (`@4C16C20`), an empty handler that does nothing.
}


def cells(kind):
    return 2 if kind in ("Entity", "Ped", "Vehicle", "Object", "Pickup", "Vector3") else 1


def correct(natives):
    for key, correction in CORRECTIONS.items():
        native = natives.get(key)
        if native is None:
            sys.exit(f"0x{key:016X}: corrected, but not in the table")
        if "parameters" in correction:
            new = correction["parameters"]
            if sum(cells(kind) for _, kind in new) != sum(cells(kind) for _, kind in native["parameters"]):
                sys.exit(f"{native['name']}: its correction does not add up to its argument cells")
            native["parameters"] = list(new)
        if "returns" in correction:
            native["returns"] = correction["returns"]
        if correction.get("deny"):
            native["deny"] = True


# Natives whose handlers were read in this build, one row each (docs/design/NATIVES-TRACED.md):
# hash, then the name, confidence, return, parameters and flags as the table writes them. An
# empty field keeps what the sources say; `-` in flags clears a `deny`; `framework-only` refuses
# the native to resources only. Applied after CORRECTIONS.
TRACED = Path(__file__).resolve().parent / "traced.tsv"
# The same rows, one file per part of the natives worked on at the same time (evidence in
# docs/design/natives-traced/, one page each). Applied after traced.tsv: a field that is not
# empty replaces the one there, and a new name keeps the one it replaces as an alias. The files
# have no order among themselves, so two that give one field two values stop the run.
TRACED_PARTS = Path(__file__).resolve().parent / "traced"
COLUMNS = "# hash\trva\tnamespace\tname\tconfidence\treturn\tparameters\taliases\tflags\tlayout\tpools"
TRACED_FIELDS = ("name", "confidence", "returns", "parameters", "flags")


def read_traced(path):
    """The rows of one traced file, by hash."""
    rows = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        fields = line.split("\t")
        if len(fields) != 1 + len(TRACED_FIELDS):
            sys.exit(f"{path.name}: {fields[0]}: {1 + len(TRACED_FIELDS)} columns are expected")
        key = int(fields[0], 16)
        if key in rows:
            sys.exit(f"{path.name}: 0x{key:016X} is there twice")
        rows[key] = dict(zip(TRACED_FIELDS, fields[1:]))
    return rows


def load_traced(first=TRACED, parts=TRACED_PARTS):
    """The rows of traced.tsv with those of every file of traced/ put over them."""
    rows = read_traced(first) if first.exists() else {}
    given = {}
    for path in sorted(parts.glob("*.tsv")):
        for key, row in read_traced(path).items():
            merged = rows.setdefault(key, dict.fromkeys(TRACED_FIELDS, ""))
            for field, value in row.items():
                if not value:
                    continue
                other, before = given.setdefault((key, field), (path.name, value))
                if before != value:
                    sys.exit(
                        f"0x{key:016X}: traced/{other} and traced/{path.name} change its {field} differently:\n"
                        f"  {other}: {before}\n  {path.name}: {value}"
                    )
                if field == "name":
                    merged.setdefault("replaces", merged["name"])
                merged[field] = value
    return rows


# Buffer layouts of pointer parameters (docs/design/NATIVES-TRACED.md, batch "native buffers"):
# hash, parameter, layout, by (`audit` or `hand`), evidence. Applied after traced.tsv.
LAYOUTS = Path(__file__).resolve().parent / "layouts.tsv"
LAYOUT_FIELDS = ("hash", "parameter", "layout", "by", "evidence")
LAYOUT_TOKEN = re.compile(r"^(at(0|8)|in[0-9a-f]+|ptr[0-9a-f]+|size[0-9a-f]+|class[0-9A-F]{8}(\|[0-9A-F]{8})*)$")


def is_pointer(kind):
    return kind.endswith("*") and kind != "const char*"


def apply_layouts(natives):
    """Give pointer parameters their layouts; a row naming a parameter the native lacks, or one
    that is not a pointer, stops the run."""
    for native in natives.values():
        native["layouts"] = {}
    if not LAYOUTS.exists():
        return
    for line in LAYOUTS.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        fields = dict(zip(LAYOUT_FIELDS, line.split("\t")))
        if len(line.split("\t")) != len(LAYOUT_FIELDS) or fields["by"] not in ("audit", "hand"):
            sys.exit(f"layouts.tsv: {line}: {len(LAYOUT_FIELDS)} columns, `by` audit or hand")
        native = natives.get(int(fields["hash"], 16))
        if native is None:
            sys.exit(f"layouts.tsv: {fields['hash']} is not in the table")
        kinds = dict(native["parameters"])
        if fields["parameter"] not in kinds:
            sys.exit(f"layouts.tsv: {native['name']} takes no `{fields['parameter']}`")
        if not is_pointer(kinds[fields["parameter"]]):
            sys.exit(f"layouts.tsv: {native['name']}.{fields['parameter']} is not a pointer")
        if any(not LAYOUT_TOKEN.match(token) for token in fields["layout"].split(",")):
            sys.exit(f"layouts.tsv: {native['name']}.{fields['parameter']}: `{fields['layout']}`")
        if native["layouts"].setdefault(fields["parameter"], fields["layout"]) != fields["layout"]:
            sys.exit(f"layouts.tsv: {native['name']}.{fields['parameter']} is there twice")


# Pool handles of parameters (docs/design/NATIVES-TRACED.md, "Pool handles"): hash, parameter
# (`name` or `name+<hex>` for a dword of its buffer), pool (`handles`, `instances`, `interiors`,
# `texts`, `!` for a live handle), by (`scan`, `hand` or `kind`), evidence. Applied after layouts.
POOLS = Path(__file__).resolve().parent / "pools.tsv"
POOL_FIELDS = ("hash", "parameter", "pool", "by", "evidence")
POOL_NAMES = ("handles", "instances", "interiors", "texts")
POOL_PARAMETER = re.compile(r"^([A-Za-z0-9_]+)(?:\+([0-9a-f]+))?$")
# The one-cell whole numbers a handle may be given as.
POOL_KINDS = {"int", "Any", "Hash", "Volume", "ItemSet", "Prompt", "Interior", "ScrHandle", "Cam", "Blip",
              "AnimScene", "FireId"}
# Every buffer a native gets (crates/romevi-natives/src/layout.rs, OUT_BYTES).
OUT_BYTES = 512


def apply_pools(natives):
    """Give parameters their pools; a row naming a native or parameter the table lacks, an unknown
    pool, an offset on a parameter that is not a pointer with a layout, no offset on a pointer,
    or a parameter and offset named twice stops the run."""
    for native in natives.values():
        native["pools"] = []
    if not POOLS.exists():
        return
    for line in POOLS.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        fields = dict(zip(POOL_FIELDS, line.split("\t")))
        if len(line.split("\t")) != len(POOL_FIELDS) or fields["by"] not in ("scan", "hand", "kind"):
            sys.exit(f"pools.tsv: {line}: {len(POOL_FIELDS)} columns, `by` scan, hand or kind")
        native = natives.get(int(fields["hash"], 16))
        if native is None:
            sys.exit(f"pools.tsv: {fields['hash']} is not in the table")
        match = POOL_PARAMETER.match(fields["parameter"])
        if match is None:
            sys.exit(f"pools.tsv: {native['name']}: `{fields['parameter']}` is not `name` or `name+<hex>`")
        name, offset = match.group(1), match.group(2)
        kinds = dict(native["parameters"])
        if name not in kinds:
            sys.exit(f"pools.tsv: {native['name']} takes no `{name}`")
        if fields["pool"].rstrip("!") not in POOL_NAMES or fields["pool"].count("!") > 1:
            sys.exit(f"pools.tsv: {native['name']}.{name}: `{fields['pool']}` is not a pool")
        if offset is None and kinds[name] not in POOL_KINDS:
            sys.exit(f"pools.tsv: {native['name']}.{name} is not a one-cell whole number")
        if offset is not None and (name not in native.get("layouts", {}) or int(offset, 16) + 4 > OUT_BYTES):
            sys.exit(f"pools.tsv: {native['name']}.{fields['parameter']}: an offset needs a pointer with a layout")
        if any(entry[0] == fields["parameter"] for entry in native["pools"]):
            sys.exit(f"pools.tsv: {native['name']}.{fields['parameter']} is there twice")
        native["pools"].append((fields["parameter"], fields["pool"]))


def pools_column(native):
    order = [name for name, _ in native["parameters"]]
    entries = sorted(native.get("pools", []), key=lambda entry: (order.index(entry[0].split("+")[0]), entry[0]))
    return ";".join(f"{parameter}={pool}" for parameter, pool in entries)


def layout_column(native):
    return ";".join(
        f"{name}={native['layouts'][name]}" for name, _ in native["parameters"] if name in native.get("layouts", {})
    )


def parse_parameters(text):
    return [tuple(p.split(":", 1)) for p in text.split(",") if p]


def rename(native, name, replaced):
    """Give a native its name; `replaced`, the name it had until now, stays one of its aliases."""
    aliases = native["aliases"]
    if replaced and not UNNAMED.match(replaced):
        aliases = aliases + [replaced]
    native["name"] = name
    kept = {}
    for alias in aliases:
        if squash(alias) != squash(name):
            kept.setdefault(squash(alias), alias)
    native["aliases"] = list(kept.values())


def apply_traced(natives):
    """Give the read handlers' names, confidences, results, parameters and flags to the table."""
    for key, row in load_traced().items():
        native = natives.get(key)
        if native is None:
            sys.exit(f"traced.tsv: 0x{key:016X} is not in the table")
        if row["parameters"]:
            new = parse_parameters(row["parameters"])
            if sum(cells(kind) for _, kind in new) != sum(cells(kind) for _, kind in native["parameters"]):
                sys.exit(f"traced.tsv: {native['name']}: the parameters do not add up to its argument cells")
            native["parameters"] = new
        if row["name"]:
            if not NAME.match(row["name"]):
                sys.exit(f"traced.tsv: {row['name']}: not a native's name")
            # A name of traced/ replaces the one traced.tsv or else the sources give.
            rename(native, row["name"], (row["replaces"] or native["name"]) if "replaces" in row else None)
        if row["confidence"]:
            native["confidence"] = row["confidence"]
        if row["returns"]:
            native["returns"] = row["returns"]
        if row["flags"] == "deny":
            native["deny"] = True
        elif row["flags"] == "-":
            native["deny"] = False
        elif row["flags"] == "framework-only":
            native["framework"] = True
        elif row["flags"]:
            sys.exit(f"traced.tsv: 0x{key:016X}: unknown flags {row['flags']!r}")
    taken = {}
    for native in natives.values():
        for name in [native["name"]] + native["aliases"]:
            if UNNAMED.match(name):
                continue
            if taken.setdefault(squash(name), native["hash"]) != native["hash"]:
                sys.exit(f"{name}: two natives would answer to this name")


def read_table(path):
    """The table as written, for --table-only: its header lines and its natives."""
    header, natives = [], {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("#"):
            header.append(line)
            continue
        if not line:
            continue
        h, rva, namespace, name, confidence, returns, parameters, aliases, flags = line.split("\t")[:9]
        natives[int(h, 16)] = {
            "hash": int(h, 16),
            "rva": int(rva, 16),
            "namespace": namespace,
            "name": name,
            "confidence": confidence,
            "returns": returns,
            "parameters": parse_parameters(parameters),
            "aliases": [a for a in aliases.split(",") if a],
            "deny": flags == "deny",
            "framework": flags == "framework-only",
        }
    return header, natives


def squash(name):
    """How names are compared: SET_ENTITY_HEALTH, SetEntityHealth and _SET_ENTITY_HEALTH are one."""
    return name.replace("_", "").upper()


def clean(name, index):
    name = re.sub(r"[^A-Za-z0-9_]", "", name or "")
    return name or f"arg{index}"


def table_only(out, docs):
    """Apply the traced rows to the table as it is (its sources not at hand), and rewrite the docs."""
    header, natives = read_table(out)
    # The refused earlier names, as the last full generation listed them.
    by_name = {n["name"]: n for n in natives.values()}
    refused = []
    index = docs / "README.md"
    if index.exists():
        for match in re.finditer(r"^- `([A-Z0-9_]+)`: is `([A-Za-z0-9_]+)`$", index.read_text(encoding="utf-8"), re.M):
            if match.group(2) in by_name:
                refused.append((match.group(1), by_name[match.group(2)]))
    apply_traced(natives)
    apply_layouts(natives)
    apply_pools(natives)
    header = [line for line in header if not line.startswith("# hash\t")] + [COLUMNS]
    rows = sorted(natives.values(), key=lambda n: (n["namespace"], n["name"]))
    write_table(out, header, rows)
    write_docs(docs, rows, refused)
    print(f"{len(rows)} natives, {len(load_traced())} traced rows applied")


def write_table(out, header, rows):
    lines = list(header)
    for n in rows:
        lines.append(
            "\t".join(
                [
                    f"{n['hash']:016X}",
                    f"{n['rva']:X}",
                    n["namespace"],
                    n["name"],
                    n["confidence"],
                    n["returns"],
                    ",".join(f"{name}:{kind}" for name, kind in n["parameters"]),
                    ",".join(n["aliases"]),
                    flags_column(n),
                    layout_column(n),
                ]
                + ([pools_column(n)] if n.get("pools") else [])
            )
        )
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--table-only", action="store_true",
                        help="apply traced.tsv and traced/ to the table as written, without the sources")
    parser.add_argument("--nova", type=Path)
    parser.add_argument("--vise", type=Path)
    parser.add_argument("--hashdb", type=Path)
    parser.add_argument("--note", action="append", default=[], help="a `source=revision` line for the header")
    parser.add_argument("--out", type=Path, default=ROOT / "crates/romevi-natives/data/natives.tsv")
    parser.add_argument("--docs", type=Path, default=ROOT / "docs/natives")
    args = parser.parse_args()
    if args.table_only:
        table_only(args.out, args.docs)
        return
    if args.nova is None:
        parser.error("--nova is required (or --table-only)")

    bindings = json.loads((args.nova / "assets/natives/1794606036.json").read_text(encoding="utf-8"))["natives"]
    reviewed = [
        json.loads(line)
        for line in (args.nova / "assets/natives/reviewed-natives.jsonl").read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]

    # The primary table: one row a handler, typed. `bindings` adds what must not be called and
    # the earlier spellings of a name.
    natives = {}
    for row in reviewed:
        key = int(row["hash"], 16)
        parameters = [(clean(p["name"], i), p["type"]) for i, p in enumerate(row["parameters"])]
        if sum(p["vm_cells"] for p in row["parameters"]) != row["arg_cells"]:
            sys.exit(f"{row['name']}: its parameters do not add up to its argument cells")
        returns = row["return_type"]
        usual = 0 if returns == "void" else 2 if returns in TWO_CELLS else 1
        if row["return_cells"] != usual:
            returns = f"{returns}/{row['return_cells']}"
        natives[key] = {
            "hash": key,
            "rva": int(row["handler_rva"], 16),
            "namespace": "" if row["namespace"] == "_UNNAMED" else row["namespace"],
            "name": row["name"],
            "confidence": row["name_confidence"],
            "returns": returns,
            "parameters": parameters,
            "aliases": [],
            "deny": False,
        }
    refused = []
    earlier = []
    for name, entry in bindings.items():
        native = natives[int(entry["id"], 16)]
        if int(entry["rva"], 16) != native["rva"]:
            sys.exit(f"{name}: the two primary files disagree about its handler")
        if "alias_of" in entry:
            # A denied earlier spelling had another meaning: calling it by that name is a mistake.
            (refused if entry.get("deny") else earlier).append((name, native))
        elif entry.get("deny"):
            native["deny"] = True

    taken = {}
    for native in natives.values():
        if native["confidence"] != "unnamed":
            if not NAME.match(native["name"]):
                sys.exit(f"{native['name']}: not a native's name")
            if taken.setdefault(squash(native["name"]), native["hash"]) != native["hash"]:
                sys.exit(f"{native['name']}: two natives would answer to this name")

    counts = Counter()

    def propose(native, name, source, named):
        """Give an unnamed native a name, or a named one an alias, unless another has it."""
        if not NAME.match(name) or UNNAMED.match(name):
            return
        key = squash(name)
        owner = taken.get(key)
        if owner is not None:
            counts[f"{source}: same name" if owner == native["hash"] else f"{source}: name taken by another native"] += 1
            return
        taken[key] = native["hash"]
        if native["confidence"] == "unnamed":
            native["name"] = name
            native["confidence"] = f"{source}:{'named' if named else 'proposed'}"
            counts[f"{source}: named an unnamed native"] += 1
        else:
            native["aliases"].append(name)
            counts[f"{source}: alias"] += 1

    for name, native in earlier:
        propose(native, name, "nova", True)
    if args.vise:
        for entry in json.loads(args.vise.read_text(encoding="utf-8"))["natives"]:
            native = natives.get(int(entry["hash"], 16))
            namespace, _, name = entry["name"].rpartition("::")
            if native is None:
                counts["vise: not in this build's table"] += 1
                continue
            if entry.get("rva") and int(entry["rva"], 16) != native["rva"]:
                sys.exit(f"{entry['name']}: VISE has another handler for it")
            propose(native, name, "vise", not name.startswith("_"))
            if not native["namespace"] and namespace:
                native["namespace"] = namespace
    if args.hashdb:
        with args.hashdb.open(encoding="utf-8", newline="") as file:
            for row in csv.DictReader(file, delimiter="\t"):
                native = natives.get(int(row["hash"], 16))
                # Only names an MIT source stands behind; the PS5 columns are not read at all.
                if native is None or not re.search(r"openrage|ragengineer", row["confidence"]):
                    continue
                for name in row["names"].split("|"):
                    propose(native, name.strip(), "hashdb", not name.strip().startswith("_"))
                if not native["namespace"] and row["namespace"]:
                    native["namespace"] = row["namespace"]

    correct(natives)
    for native in natives.values():
        if native["confidence"] == "unnamed":
            native["name"] = f"_0x{native['hash']:016X}"
        native["namespace"] = native["namespace"] or "UNSORTED"
    apply_traced(natives)
    apply_layouts(natives)
    apply_pools(natives)

    rows = sorted(natives.values(), key=lambda n: (n["namespace"], n["name"]))
    header = [
        "# ROME VI native table. Generated by tools/natives/generate.py: do not edit.",
        f"# Game build {BUILD}. Sources and licences: tools/natives/NOTICE.md.",
    ]
    header += [f"# {note}" for note in args.note]
    header.append(COLUMNS)
    write_table(args.out, header, rows)

    write_docs(args.docs, rows, refused)
    named = sum(1 for n in rows if not UNNAMED.match(n["name"]))
    print(f"{len(rows)} natives, {named} named, {sum(len(n['aliases']) for n in rows)} aliases, "
          f"{sum(n['deny'] for n in rows)} denied, {len(refused)} earlier names refused")
    for what, count in sorted(counts.items()):
        print(f"  {what}: {count}")


def flags_column(native):
    """The flags column: `deny` wins over `framework-only`."""
    if native["deny"]:
        return "deny"
    return "framework-only" if native.get("framework") else ""


def signature(native):
    parameters = ", ".join(f"{kind} {name}" for name, kind in native["parameters"])
    return f"{native['returns']} {native['name']}({parameters})"


def write_docs(folder, rows, refused):
    folder.mkdir(parents=True, exist_ok=True)
    for old in folder.glob("*.md"):
        old.unlink()
    spaces = defaultdict(list)
    for native in rows:
        spaces[native["namespace"]].append(native)
    index = [
        "# Game natives",
        "",
        "Generated by `tools/natives/generate.py` from `crates/romevi-natives/data/natives.tsv`: do not edit.",
        f"Game build {BUILD}. How to call one from a server script: [Game natives in HOSTING.md](../HOSTING.md#game-natives).",
        "Where the names and types come from, and their licences: [tools/natives/NOTICE.md](../../tools/natives/NOTICE.md).",
        "",
        f"{len(rows)} natives. A name starting `_` was proposed by somebody without proof; `_0x…` has no",
        "name yet and does not run: only natives listed here under a name do. The confidence column is the source's own word for how the",
        "name is known; parameter names like `arg2` and types like `Any` are not known yet.",
        "",
        "| Namespace | Natives | Named |",
        "|---|---|---|",
    ]
    for space in sorted(spaces):
        natives = spaces[space]
        named = sum(1 for n in natives if not UNNAMED.match(n["name"]))
        index.append(f"| [{space}]({space}.md) | {len(natives)} | {named} |")
        page = [
            f"# {space}",
            "",
            "Generated by `tools/natives/generate.py`: do not edit. [All namespaces](README.md).",
            "",
            "| Native | Hash | Name known | Also called |",
            "|---|---|---|---|",
        ]
        for n in natives:
            also = ", ".join(f"`{alias}`" for alias in n["aliases"])
            deny = (" **Refused: never callable.**" if n["deny"]
                    else " **Refused to resources: only the framework calls it.**" if n.get("framework")
                    else "")
            page.append(f"| `{signature(n)}`{deny} | `0x{n['hash']:016X}` | {n['confidence']} | {also} |")
        (folder / f"{space}.md").write_text("\n".join(page) + "\n", encoding="utf-8", newline="\n")
    if refused:
        index += ["", "## Earlier names that are refused", "",
                  "These spellings once named a native that turned out to do something else. They are not",
                  "aliases: use the native's real name.", ""]
        index += [f"- `{name}`: is `{native['name']}`" for name, native in sorted(refused)]
    (folder / "README.md").write_text("\n".join(index) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
