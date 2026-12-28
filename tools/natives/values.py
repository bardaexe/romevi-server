#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Write the lists of values and flags the natives' parameters take.

    python tools/natives/values.py --research <folder> [--check]

Reads tools/natives/values.toml (which list a parameter takes, and how that is known),
tools/natives/names-in-memory.tsv (names the running game holds as texts, for hashes its reflection
data leaves without a name) and, from the research folder, what was read from the game on this PC:

  schema-names.tsv, schema-ragepar-only.tsv
                           the game's own reflection data: every list with its values, each value's
                           name hash, and the name when its hash is that name's
  script-literal-cells.tsv the numbers the game's own scripts give a native, by argument cell
  script-call-coverage.tsv how many cells those calls pass, which a native's signature must match

and writes to crates/romevi-natives/data/natives/:

  value-lists.tsv   the lists: id, title, kind, about, example, members
  values.tsv        their values: list, value, name, sure, meaning; a value with no name is one
                    the game has and whose meaning is not known
  value-uses.tsv    native, parameter, list, sure
  values-seen.tsv   for a parameter that takes flags or one of a set of values and has no list:
                    the numbers the game's own scripts give it, the most used first

A name is `proven` when its hash is the one in the game's data, `concluded` when only a word list's
spelling fits that hash. With --check nothing is written and a difference is an error. Standard
library only.
"""

import argparse
import collections
import csv
import json
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BINDINGS = ROOT / "tools/natives/values.toml"
MORE_NAMES = ROOT / "tools/natives/names-in-memory.tsv"
DATA = ROOT / "crates/romevi-natives/data/natives"
REFERENCE = ROOT / "docs/api/romevi-api.json"

PROVEN = "proven"
CONCLUDED = "concluded"
NUMBER_TYPES = ("int", "Hash", "Hash64")
# Types that fill two argument cells; every other type fills one.
WIDE_TYPES = ("Entity", "Vehicle", "Ped", "Object", "Vector3", "Pickup")
# The last names of a list that only count it.
COUNTERS = re.compile(r"(^|_)(NUM|MAX|COUNT|TOTAL)(_|$)|^UNDEFINED_INPUT$", re.I)

FLAGS_PARAMETER = re.compile(r"^(?!flag\d)(?!.*And).*(flags?|bitset|mask)$", re.I)
VALUES_PARAMETER = re.compile(
    r"^(type|mode|style|state|status|reason|response|behaviour|options|priority|kind|usage|level)$"
    r"|.*(Type|Mode|Style|Kind|Response|Behaviour|Priority|Status|Intensity|Range|Ability|Order)$"
)
NOT_A_CHOICE = re.compile(r"^(taskTypeToken|weatherType.*|scenarioType|volumeType|trackedType|heatType)$")
MOST_VALUE = 4096  # a larger number is a hash or an amount, not one of a set
MOST_CHOICES = 40
MOST_MASKS = 12
SIGN_BIT = 1 << 31
WORD = 1 << 32


def read_tsv(path):
    with open(path, encoding="utf-8", newline="") as handle:
        return list(csv.DictReader(handle, delimiter="\t", quoting=csv.QUOTE_NONE))


def read_enums(*paths, more_names, chance_names):
    """{hash: (the list's name, {value: (name, sure)})} of the game's reflection data.

    `more_names` is {hash of a name: name}, for names the reflection data has only the hash of;
    `chance_names` are spellings that fit a hash and are not its name."""
    names, values = {}, collections.defaultdict(dict)
    for row in (row for path in paths for row in read_tsv(path)):
        if row["kind"] == "enum":
            names.setdefault(row["owner_hash"], row["resolved_name"])
        elif row["kind"] == "enum_value":
            spellings = [word for word in re.split(r"[|,; ]+", row["candidate_spellings"]) if word and word not in chance_names]
            name, sure = row["resolved_name"] or more_names.get(int(row["schema_hash"], 16), ""), PROVEN
            if not name:
                name, sure = (spellings[0], CONCLUDED) if len(spellings) == 1 else ("", "")
            known = values[row["owner_hash"]]
            value = int(row["field_offset_or_enum_value"], 0)
            if value not in known or not known[value][0] or COUNTERS.search(known[value][0]):
                known[value] = (name, sure)
    return {hash_: (names.get(hash_, ""), found) for hash_, found in values.items()}


def list_values(entry, enums):
    """A list's rows: (value, name, sure, meaning)."""
    if "values" in entry:
        return [(row["value"], row.get("name", ""), row.get("sure", ""), row.get("meaning", "")) for row in entry["values"]]
    wanted = entry["enum"]
    found = [values for hash_, (name, values) in enums.items() if wanted in (hash_, name)]
    if len(found) != 1:
        sys.exit(f"{entry['id']}: {len(found)} lists are called {wanted}")
    rows = []
    for value, (name, sure) in sorted(found[0].items()):
        if not entry.get("first", value) <= value <= entry.get("last", value) or COUNTERS.search(name):
            continue
        if entry["kind"] == "flags" and value < 0 or entry["kind"] == "names" and not name:
            continue
        rows.append((value, name, sure, ""))
    return rows


class Scripts:
    """The numbers the game's own scripts give natives."""

    def __init__(self, folder):
        self.cells = collections.defaultdict(dict)
        for row in read_tsv(folder / "script-literal-cells.tsv"):
            key = (int(row["native_hash"], 16), int(row["vm_cell"]))
            self.cells[key][int(row["literal_bits_hex"], 16)] = int(row["site_count"])
        self.counts = {
            int(row["native_hash"], 16): {int(cells) for cells in re.findall(r"(\d+)>\d+", row["arg_cells_to_result_cells"])}
            for row in read_tsv(folder / "script-call-coverage.tsv")
        }

    def given(self, native, index):
        """{number: calls} for a parameter, empty when the signature does not fit the calls."""
        widths = [2 if parameter["type"] in WIDE_TYPES else 1 for parameter in native["params"]]
        hash_ = int(native["hash"], 16)
        if sum(widths) not in self.counts.get(hash_, ()):
            return {}
        given = collections.Counter()
        for value, calls in self.cells.get((hash_, sum(widths[:index])), {}).items():
            if native["params"][index]["type"] == "int":
                value %= WORD
                value -= WORD if value >= SIGN_BIT else 0
            given[value] += calls
        return given


def uses_of(lists, natives):
    """{(native, parameter): (list, sure)}: the first use that matches a parameter."""
    uses = {}
    for entry in lists:
        for use in entry["uses"]:
            matched = False
            for native in natives:
                if use.get("domain", native["domain"]) != native["domain"] or not re.fullmatch(use["native"], native["name"]):
                    continue
                for parameter in native["params"]:
                    if parameter["type"] in NUMBER_TYPES and re.fullmatch(use["parameter"], parameter["name"]):
                        matched = True
                        uses.setdefault((native["name"], parameter["name"]), (entry["id"], use["sure"]))
            if not matched:
                sys.exit(f"{entry['id']}: no native matches {use['native']} {use['parameter']}")
    return uses


def misfits(entry, rows, given):
    """The numbers scripts give that a list does not have."""
    known = {row[0] for row in rows}
    if entry["kind"] == "names":
        return []
    if entry["kind"] == "flags":
        return [value for value in given if value > 0 and any(value >> bit & 1 and bit not in known for bit in range(value.bit_length()))]
    return [value for value in given if value not in known]


def seen_of(natives, uses, scripts):
    """values-seen.tsv's rows, for the parameters without a list."""
    rows = []
    for native in natives:
        for index, parameter in enumerate(native["params"]):
            name = parameter["name"]
            if (native["name"], name) in uses or parameter["type"] not in NUMBER_TYPES or NOT_A_CHOICE.match(name):
                continue
            flags = bool(FLAGS_PARAMETER.match(name))
            if not flags and not VALUES_PARAMETER.match(name):
                continue
            given = scripts.given(native, index)
            if not flags and (len(given) > MOST_CHOICES or any(abs(value) >= MOST_VALUE for value in given)):
                continue
            order = [value for value, _ in sorted(given.items(), key=lambda item: (-item[1], item[0]))]
            order = [value for value in order if value >= 0][:MOST_MASKS] if flags else order
            if order:
                rows.append((native["name"], name, "flags" if flags else "values", " ".join(map(str, order))))
    return rows


def table(header, rows):
    lines = ["\t".join(header)] + ["\t".join(str(cell) for cell in row) for row in rows]
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--research", type=Path, required=True)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()

    bindings = tomllib.loads(BINDINGS.read_text(encoding="utf-8"))
    lists = bindings["list"]
    natives = json.loads(REFERENCE.read_text(encoding="utf-8"))["natives"]["entries"]
    more_names = {int(row["hash"], 16): row["name"] for row in read_tsv(MORE_NAMES)}
    schemas = (args.research / "schema-names.tsv", args.research / "schema-ragepar-only.tsv")
    enums = read_enums(*schemas, more_names=more_names, chance_names=bindings["chance_names"])
    scripts = Scripts(args.research)
    values = {entry["id"]: list_values(entry, enums) for entry in lists}
    uses = uses_of(lists, natives)

    by_name = {native["name"]: native for native in natives}
    by_id = {entry["id"]: entry for entry in lists}
    for (native, parameter), (id_, sure) in sorted(uses.items()):
        index = [p["name"] for p in by_name[native]["params"]].index(parameter)
        for value in misfits(by_id[id_], values[id_], scripts.given(by_name[native], index)):
            print(f"note: scripts give {native}.{parameter} {value}, which {id_} ({sure}) does not have")

    files = {
        "value-lists.tsv": table(
            ("id", "title", "kind", "about", "example", "members"),
            [(e["id"], e["title"], e["kind"], e["about"], e.get("example", ""), " ".join(e.get("members", []))) for e in lists],
        ),
        "values.tsv": table(("list", "value", "name", "sure", "meaning"), [(e["id"], *row) for e in lists for row in values[e["id"]]]),
        "value-uses.tsv": table(("native", "parameter", "list", "sure"), [(*key, *use) for key, use in sorted(uses.items())]),
        "values-seen.tsv": table(("native", "parameter", "kind", "values"), seen_of(natives, uses, scripts)),
    }
    for name, text in files.items():
        path = DATA / name
        if args.check:
            if not path.is_file() or path.read_text(encoding="utf-8") != text:
                sys.exit(f"{path} is not what this script writes")
        else:
            path.write_text(text, encoding="utf-8", newline="\n")
        print(f"{name}: {text.count(chr(10)) - 1} rows")
    sure = collections.Counter(row[2] or "unknown" for rows in values.values() for row in rows)
    print("values:", dict(sure), "uses:", dict(collections.Counter(use[1] for use in uses.values())))


if __name__ == "__main__":
    main()
