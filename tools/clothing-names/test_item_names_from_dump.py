# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Tests for item-names-from-dump.py: python -I -m unittest discover -s tools/clothing-names -p "test_*.py"."""

import importlib.util
import os
import pathlib
import struct
import tempfile
import unittest

spec = importlib.util.spec_from_file_location(
    "item_names_from_dump", pathlib.Path(__file__).with_name("item-names-from-dump.py")
)
tool = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tool)


def wide(text):
    return text.encode("utf-16-le")


def minidump(ranges, memory64=True, regions=(), modules=()):
    """A small minidump: `ranges` is [(address, bytes)]; `regions` [(base, allocation_base, size,
    type)]; `modules` [(base, size, name)]."""
    streams = []  # (type, bytes) with rvas fixed up below
    count = 1 + bool(regions) + bool(modules)
    directory_rva = 32
    offset = directory_rva + 12 * count
    blobs = []

    def place(kind, data):
        nonlocal offset
        streams.append((kind, len(data), offset))
        blobs.append(data)
        offset += len(data)

    if regions:
        entries = b"".join(
            struct.pack("<QQIIQIIII", base, allocation, 4, 0, size, 0x1000, 4, kind, 0)
            for base, allocation, size, kind in regions
        )
        place(tool.MEMORY_INFO_LIST, struct.pack("<IIQ", 16, 48, len(regions)) + entries)
    if modules:
        names_at = offset + 4 + 108 * len(modules)
        entries, names = b"", b""
        for base, size, name in modules:
            entry = struct.pack("<QIIII", base, size, 0, 0, names_at + len(names))
            entries += entry + bytes(108 - len(entry))
            names += struct.pack("<I", len(wide(name))) + wide(name)
        place(tool.MODULE_LIST, struct.pack("<I", len(modules)) + entries + names)
    if memory64:
        list_size = 16 + 16 * len(ranges)
        base_rva = offset + list_size
        table = struct.pack("<QQ", len(ranges), base_rva) + b"".join(
            struct.pack("<QQ", address, len(data)) for address, data in ranges
        )
        place(tool.MEMORY64_LIST, table)
        blobs.append(b"".join(data for _, data in ranges))
    else:
        list_size = 4 + 16 * len(ranges)
        data_rva = offset + list_size
        table = struct.pack("<I", len(ranges))
        for address, data in ranges:
            table += struct.pack("<QII", address, len(data), data_rva)
            data_rva += len(data)
        place(tool.MEMORY_LIST, table)
        blobs.append(b"".join(data for _, data in ranges))
    header = struct.pack("<IIIIIIQ", tool.SIGNATURE, 0xA793, len(streams), directory_rva, 0, 0, 0)
    directory = b"".join(struct.pack("<III", kind, size, rva) for kind, size, rva in streams)
    return header + directory + b"".join(blobs)


class Dump(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)

    def scan(self, data, chunk=1 << 20, **kwargs):
        path = os.path.join(self.folder.name, "game.dmp")
        with open(path, "wb") as handle:
            handle.write(minidump(data, **kwargs))
        return tool.scan(path, chunk)


class Matching(Dump):
    def test_names_in_both_encodings_and_any_case_are_found_bounded(self):
        memory = (
            b"\x00GARMENT_S01_JacketBomber_MR1_001_001\x00"
            + b"..costume_heist_fr1;"
            + wide("garment_s01_hatbucket_fr1_002_003")
            + b"\x00\x00"
            + b"xgarment_inside_a_word "  # a name character right before: not a name
            + b"garment_ab "  # too short
            + b"garment_" + b"a" * 97 + b" "  # too long
            + b"costume_" + b"b" * 96 + b"\x00"  # the longest allowed
            + b"garment_%s_fr1 "  # a format string
            + b"garment_s01_jacketbomber_mr1_001_001\x00"  # the same name again
        )
        names, stats, _ = self.scan([(0x10000, memory)])
        self.assertEqual(
            sorted(names),
            sorted(
                [
                    "garment_s01_jacketbomber_mr1_001_001",
                    "costume_heist_fr1",
                    "garment_s01_hatbucket_fr1_002_003",
                    "costume_" + "b" * 96,
                ]
            ),
        )
        bomber = names["garment_s01_jacketbomber_mr1_001_001"]
        self.assertEqual(bomber[0], 0x10001)
        self.assertEqual(bomber[1], 2)
        self.assertEqual(names["garment_s01_hatbucket_fr1_002_003"][2], {2})
        self.assertEqual(stats["hits"], 5)
        self.assertEqual(stats["utf16"], 1)
        self.assertEqual((stats["garment"], stats["costume"]), (2, 2))

    def test_a_name_cut_by_a_chunk_edge_is_found_once_whole(self):
        name = b"garment_s01_shadessquare_mr1_004_029"
        for encoded in (name, wide(name.decode())):
            for cut in range(1, len(encoded) + 2):
                # A small chunk puts the edge inside the name, at every place in turn.
                chunk = 64
                lead = b"\x00" * (chunk - cut)
                memory = lead + encoded + b"\x00" * 200 + encoded + b"\x00\x00"
                names, stats, _ = self.scan([(0x7000_0000, memory)], chunk=chunk)
                with self.subTest(wide=encoded != name, cut=cut):
                    self.assertEqual(list(names), [name.decode()])
                    self.assertEqual(stats["hits"], 2)
                    self.assertEqual(names[name.decode()][0], 0x7000_0000 + len(lead))

    def test_a_long_word_cut_by_a_chunk_edge_is_not_a_name(self):
        memory = b"\x00" * 60 + b"garment_" + b"z" * 120 + b"\x00"
        names, _, _ = self.scan([(0x1000, memory)], chunk=64)
        self.assertEqual(names, {})

    def test_names_end_at_a_range_s_edge_and_go_on_into_the_next_range_in_memory(self):
        first = b"\x00" * 10 + b"costume_ends_here"
        joined_a = b"\x00garment_s01_pant"
        joined_b = b"sjeans_mr1_001_001\x00"
        names, _, _ = self.scan(
            [(0x1000, first), (0x2000, joined_a), (0x2000 + len(joined_a), joined_b)]
        )
        self.assertEqual(sorted(names), ["costume_ends_here", "garment_s01_pantsjeans_mr1_001_001"])
        # A range starting with a name: nothing before it in memory.
        names, _, _ = self.scan([(0x1000, b"\x00"), (0x5000, b"garment_s01_x_mr1\x00")])
        self.assertEqual(list(names), ["garment_s01_x_mr1"])

    def test_the_old_memory_list_is_read_too(self):
        names, _, _ = self.scan(
            [(0x40000, b"\x00costume_one\x00"), (0x90000, wide("garment_two_fr1"))], memory64=False
        )
        self.assertEqual(sorted(names), ["costume_one", "garment_two_fr1"])
        self.assertEqual(names["garment_two_fr1"][0], 0x90000)


def name_table(base, strings_at, names, groups, corrupt=None):
    """Memory at `base`: the zero-ended `names` (bytes) from `strings_at`, and from 0x400 a name
    table of `groups` groups holding them, each in the slot its key picks. `corrupt`: a name whose
    slot gets a wrong key. Returns (bytes, {name: address})."""
    memory = bytearray(0x400 + groups * tool.GROUP_BYTES + 0x100)
    addresses = {}
    at = strings_at
    for name in names:
        memory[at : at + len(name) + 1] = name + b"\0"
        addresses[name] = base + at + name.index(b"GARMENT_") if b"GARMENT_" in name else base + at
        at += len(name) + 1
    for group in range(groups):
        start = 0x400 + group * tool.GROUP_BYTES
        memory[start : start + 16] = b"\x80" * 16
    for count, name in enumerate(names):
        text = name[name.index(b"GARMENT_") :] if b"GARMENT_" in name else name
        key = tool.joaat(text)
        if text == corrupt:
            key ^= 0x100
        group, slot = count % groups, count // groups
        start = 0x400 + group * tool.GROUP_BYTES
        memory[start + slot] = key & 0x7F
        struct.pack_into("<IIQ", memory, start + 16 + 16 * slot, key, 0, addresses[name])
    return bytes(memory), addresses


class Table(Dump):
    NAMES = [
        b"GARMENT_S01_HATBUCKET_MR1_001_001",
        b"zzGARMENT_S01_SHADESSQUARE_MR1_004_029",  # right after other bytes: no text match
        b"COSTUME_HEIST_FR1_001",
        b"WEAPON_PISTOL",  # not clothing
        b"PLATFORM:\\DATA\\X",  # a path name: its key is not checked
        b"GARMENT_S01_PANTSJEANS_FR1_002_003",
    ]

    def write(self, memory):
        path = os.path.join(self.folder.name, "game.dmp")
        with open(path, "wb") as handle:
            handle.write(minidump([(0x1000_0000, memory)]))
        return path

    def test_the_table_gives_names_the_text_misses(self):
        memory, addresses = name_table(0x1000_0000, 0x10, self.NAMES, groups=2)
        path = self.write(memory)
        text, _, _ = tool.scan(path)
        self.assertNotIn("garment_s01_shadessquare_mr1_004_029", text)
        names, stats, _ = tool.read_table(path)
        self.assertEqual(
            sorted(names),
            [
                "costume_heist_fr1_001",
                "garment_s01_hatbucket_mr1_001_001",
                "garment_s01_pantsjeans_fr1_002_003",
                "garment_s01_shadessquare_mr1_004_029",
            ],
        )
        hidden = names["garment_s01_shadessquare_mr1_004_029"]
        self.assertEqual(hidden[0], addresses[self.NAMES[1]])
        self.assertEqual((stats["table_groups"], stats["table_names"]), (2, 6))
        self.assertEqual((stats["garment"], stats["costume"]), (3, 1))

    def test_a_group_with_a_wrong_key_ends_the_table(self):
        # The second group holds the corrupt slot: the walk keeps the first group only.
        memory, _ = name_table(0x1000_0000, 0x10, self.NAMES, groups=2, corrupt=b"GARMENT_S01_SHADESSQUARE_MR1_004_029")
        names, stats, _ = tool.read_table(self.write(memory))
        self.assertEqual(stats["table_groups"], 1)
        self.assertEqual(sorted(names), ["costume_heist_fr1_001", "garment_s01_hatbucket_mr1_001_001"])

    def test_without_a_table_the_text_is_used(self):
        memory = b"\x00garment_s01_x_mr1_001\x00" + b"\x00" * 64
        path = self.write(memory)
        self.assertIsNone(tool.read_table(path))
        out = os.path.join(self.folder.name, "o.tsv")
        self.assertEqual(tool.main([path, "-o", out]), 0)
        with open(out + ".summary.txt", encoding="utf-8") as handle:
            self.assertIn("names found as text (no name table)", handle.read())


class Output(Dump):
    def test_the_tsv_and_summary(self):
        # The UTF-16 name after a two-byte terminator, as such text sits.
        memory = b"\x00garment_s01_shadessquare_mr1_004_029\x00\x00\x00" + wide("costume_x_fr1")
        names, stats, places = self.scan(
            [(0x20000, memory)],
            regions=[(0x20000, 0x1F000, 0x1000, 0x20000)],
            modules=[(0x1F000, 0x2000, "C:\\game\\the.dll")],
        )
        out = os.path.join(self.folder.name, "item-names.tsv")
        summary = tool.write(names, stats, places, out, 1.0)
        with open(out, encoding="ascii") as handle:
            rows = [line.rstrip("\n").split("\t") for line in handle]
        self.assertEqual(rows[0], ["name", "joaat", "address", "region_base", "hits", "encodings"])
        self.assertEqual(
            rows[1:],
            [
                ["costume_x_fr1", f"0x{tool.joaat('costume_x_fr1'):08X}", "0x20028", "0x1F000", "1", "utf16"],
                ["garment_s01_shadessquare_mr1_004_029", "0x14D06DCA", "0x20001", "0x1F000", "1", "ascii"],
            ],
        )
        self.assertIn("distinct names: 2 (garment 1, costume 1; marked mr1 1, fr1 1)", summary)
        self.assertIn("0x1F000\t2\t2\tin the.dll", summary)
        self.assertTrue(os.path.exists(out + ".summary.txt"))

    def test_joaat_is_of_the_lowercase_name(self):
        # A name the game's own data refers to by this key.
        self.assertEqual(tool.joaat("garment_s01_shadessquare_mr1_004_029"), 0x14D06DCA)
        self.assertEqual(tool.joaat("GARMENT_S01_SHADESSQUARE_MR1_004_029"), 0x14D06DCA)

    def test_not_a_minidump(self):
        path = os.path.join(self.folder.name, "x.dmp")
        with open(path, "wb") as handle:
            handle.write(b"\x00" * 64)
        with self.assertRaises(tool.DumpError):
            tool.scan(path)
        self.assertEqual(tool.main([path, "-o", os.path.join(self.folder.name, "o.tsv")]), 1)


if __name__ == "__main__":
    unittest.main()
