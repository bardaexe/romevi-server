# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Clothing item names from a full memory dump of the game.

    python -I tools/clothing-names/item-names-from-dump.py <game.dmp> [-o item-names.tsv] [--chunk-mib 16]
        [--text-only]

The game builds its item names (`garment_*`, `costume_*`) at run time, so they are found in the
game's memory, not its files. This reads a Windows minidump taken with full memory (for example
with the debugger's `.dump /ma <file>` while the player is in the world): its Memory64List
stream (a plain MemoryList is read too), range by range, in chunks, never loading it whole: a
dump may be tens of GB. Standard library only.

The names are read from the game's name table: a hash map of the names it has registered, in
groups of 16 control bytes (an empty slot is 0x80, a deleted one 0xFE, a full one the low 7 bits
of its key) each followed by 16 slots of 16 bytes, {u32 key, u32 0, u64 pointer to the name},
where the key is the JOAAT of the lowercase name and the name is stored in upper case. The table
is found from a few names found as text (below): a pointer to one of them is a slot, the slot
gives its group, and the groups are walked both ways while every full slot's key is the JOAAT of
the name it points to (path names, whose `\\` the game hashes as `/`, are the one exception and
are not item names). Every `garment_` and `costume_` name in it is taken: the text alone misses
names stored right after other bytes. In the dump of build 1.0.2.1 the table held 33,433 names
in 131,072 slots, 5,103 of them clothing.

With --text-only, or when no table is found, the names are those found as text over the whole
dump: `garment_` or `costume_` (any case), then 3 to 96 of `[a-z0-9_]`, with no name character
right before or after it, stored as single-byte text or as UTF-16. Names are kept in lower case
and deduplicated.

Writes, tab-separated, sorted by name, with a header row:

    name  joaat  address  region_base  hits  encodings

`joaat` is the 32-bit JOAAT of the lowercase name (0x + 8 hex), `address` the virtual address of
its text (the one the table points to, else the first seen), `region_base` the allocation that
address belongs to (from the dump's memory info, else the start of its range), `hits` how often it
was seen (1 for a table name), `encodings` `ascii`, `utf16` or both. A summary of the counts (and
the regions holding the most hits) goes to the console and to `<output>.summary.txt`.

Tests: python -I -m unittest discover -s tools/clothing-names -p "test_*.py"
"""

import argparse
import collections
import os
import re
import struct
import sys
import time

SIGNATURE = 0x504D444D  # "MDMP"
MODULE_LIST = 4
MEMORY_LIST = 5
MEMORY64_LIST = 9
MEMORY_INFO_LIST = 16

PREFIXES = (b"garment_", b"costume_")
PREFIX_CHARS = 8
MIN_TAIL = 3
MAX_TAIL = 96
NAME_BYTES = frozenset(b"abcdefghijklmnopqrstuvwxyz0123456789_")
# Kept from one chunk for the next, so that a name cut at a chunk's end is found whole in the
# next: longer than the longest name in UTF-16 with the character before and after it.
CARRY = 2 * (PREFIX_CHARS + MAX_TAIL + 2) + 16

# The name characters after a prefix, at most one more than allowed (so that too long shows).
TAIL = {
    1: re.compile(rb"[a-z0-9_]{0,%d}" % (MAX_TAIL + 1)),
    2: re.compile(rb"(?:[a-z0-9_]\x00){0,%d}" % (MAX_TAIL + 1)),
}
NEEDLES = {
    1: PREFIXES,
    2: tuple(bytes(b for c in prefix for b in (c, 0)) for prefix in PREFIXES),
}
ENCODING = {1: "ascii", 2: "utf16"}


NAME = re.compile(r"(garment|costume)_[a-z0-9_]{%d,%d}" % (MIN_TAIL, MAX_TAIL))
GROUP_BYTES = 16 + 16 * 16
EMPTY_CONTROLS = (0x80, 0xFE, 0xFF)
# Names found as text, then looked for as pointers to find the table.
ANCHORS = 16


def joaat(text):
    """The 32-bit JOAAT (Jenkins one-at-a-time) of the lowercase text (str or bytes)."""
    data = text.lower() if isinstance(text, bytes) else text.lower().encode("ascii")
    value = 0
    for byte in data:
        value = (value + byte) & 0xFFFFFFFF
        value = (value + (value << 10)) & 0xFFFFFFFF
        value ^= value >> 6
    value = (value + (value << 3)) & 0xFFFFFFFF
    value ^= value >> 11
    return (value + (value << 15)) & 0xFFFFFFFF


class DumpError(Exception):
    pass


Range = collections.namedtuple("Range", "address size rva")
Region = collections.namedtuple("Region", "base allocation_base size state protect type")
Module = collections.namedtuple("Module", "base size name")


def _read_at(handle, offset, size):
    handle.seek(offset)
    data = handle.read(size)
    if len(data) != size:
        raise DumpError(f"the dump ends early ({size} bytes at {offset:#x} asked for)")
    return data


def read_directory(handle):
    """The dump's streams: {type: (size, rva)} (the first of each type)."""
    header = _read_at(handle, 0, 32)
    signature, _version, count, directory = struct.unpack_from("<IIII", header)
    if signature != SIGNATURE:
        raise DumpError("not a minidump (no MDMP signature)")
    if count > 4096:
        raise DumpError(f"implausible stream count {count}")
    streams = {}
    table = _read_at(handle, directory, 12 * count)
    for index in range(count):
        kind, size, rva = struct.unpack_from("<III", table, 12 * index)
        streams.setdefault(kind, (size, rva))
    return streams


def read_ranges(handle, streams):
    """The memory the dump holds, in file order."""
    ranges = []
    if MEMORY64_LIST in streams:
        _, rva = streams[MEMORY64_LIST]
        count, base_rva = struct.unpack("<QQ", _read_at(handle, rva, 16))
        table = _read_at(handle, rva + 16, 16 * count)
        offset = base_rva
        for index in range(count):
            address, size = struct.unpack_from("<QQ", table, 16 * index)
            ranges.append(Range(address, size, offset))
            offset += size
    elif MEMORY_LIST in streams:
        _, rva = streams[MEMORY_LIST]
        (count,) = struct.unpack("<I", _read_at(handle, rva, 4))
        table = _read_at(handle, rva + 4, 16 * count)
        for index in range(count):
            address, size, data_rva = struct.unpack_from("<QII", table, 16 * index)
            ranges.append(Range(address, size, data_rva))
        ranges.sort(key=lambda r: r.rva)
    else:
        raise DumpError("the dump holds no memory (no Memory64List or MemoryList stream)")
    return ranges


def read_regions(handle, streams):
    """The dump's memory info (allocation bases, protection), when it has it."""
    if MEMORY_INFO_LIST not in streams:
        return []
    _, rva = streams[MEMORY_INFO_LIST]
    header_size, entry_size, count = struct.unpack("<IIQ", _read_at(handle, rva, 16))
    if entry_size < 48:
        return []
    table = _read_at(handle, rva + header_size, entry_size * count)
    regions = []
    for index in range(count):
        base, allocation, _ap, _a1, size, state, protect, kind = struct.unpack_from(
            "<QQIIQIII", table, entry_size * index
        )
        regions.append(Region(base, allocation, size, state, protect, kind))
    regions.sort(key=lambda r: r.base)
    return regions


def read_modules(handle, streams):
    """The modules loaded in the process, when the dump lists them."""
    if MODULE_LIST not in streams:
        return []
    _, rva = streams[MODULE_LIST]
    (count,) = struct.unpack("<I", _read_at(handle, rva, 4))
    modules = []
    for index in range(count):
        entry = _read_at(handle, rva + 4 + 108 * index, 108)
        base, size, _checksum, _stamp, name_rva = struct.unpack_from("<QIIII", entry)
        name = "?"
        try:
            (length,) = struct.unpack("<I", _read_at(handle, name_rva, 4))
            name = _read_at(handle, name_rva + 4, min(length, 1024)).decode("utf-16-le", "replace")
        except DumpError:
            pass
        modules.append(Module(base, size, os.path.basename(name.replace("\\", "/"))))
    return modules


def find_names(low, carry, final, report, first=None):
    """Every name in `low` (a chunk already lowered), single-byte and UTF-16.

    `carry` is how many bytes at its start were the end of the previous chunk of the same run of
    memory. `first`: nothing in memory comes before `low` (it starts where its run starts; by
    default when there is no carry). `final`: the run ends with this chunk. Calls `report(offset, name, unit)` once per name: one already decided in the previous
    chunk is not reported again, and one that may go on past this chunk's end is left to the next.
    """
    length = len(low)
    first = carry == 0 if first is None else first
    for unit, needles in NEEDLES.items():
        tail = TAIL[unit]
        for needle in needles:
            start = low.find(needle)
            while start != -1:
                _check(low, start, unit, tail, carry, first, final, length, report)
                start = low.find(needle, start + 1)


def _check(low, start, unit, tail, carry, first, final, length, report):
    if start < unit:
        if not first:
            return  # what comes before it is not here: the previous chunk decided it
    elif low[start - unit] in NAME_BYTES and (unit == 1 or low[start - 1] == 0):
        return  # part of a longer word
    body = start + PREFIX_CHARS * unit
    end = tail.match(low, body).end()
    chars = (end - body) // unit
    if chars > MAX_TAIL:
        return
    if end + unit > length and not final:
        return  # may go on in the next chunk, which has it whole
    if end + unit <= carry:
        return  # the previous chunk saw it whole and reported it
    if chars < MIN_TAIL:
        return
    report(start, bytes(low[start:end:unit]).decode("ascii"), unit)


def scan(path, chunk=16 << 20, progress=None, limit=None):
    """Scan a dump for names as text; returns (names, stats, places).

    `names`: {name: [first address, hits, {1 single-byte, 2 UTF-16}, region base]}. `places`:
    the 20 regions with the most hits, as (base, hits, distinct names, description). `limit`:
    stop at the end of the chunk where that many names have been found.
    """
    names = {}
    stats = collections.Counter()
    by_region = collections.defaultdict(lambda: [0, set()])
    with open(path, "rb") as handle:
        streams = read_directory(handle)
        ranges = [r for r in read_ranges(handle, streams) if r.size]
        regions = read_regions(handle, streams)
        modules = read_modules(handle, streams)
        bases = [r.base for r in regions]
        stats["ranges"] = len(ranges)
        stats["bytes"] = sum(r.size for r in ranges)

        def region_of(address):
            index = _bisect(bases, address)
            if index >= 0:
                region = regions[index]
                if address < region.base + region.size:
                    return region.allocation_base or region.base
            return None

        done = 0
        previous_end = None
        run_start = None
        tail = b""
        for number, memory in enumerate(ranges):
            if limit is not None and len(names) >= limit:
                break
            # A range right after the previous one in memory continues its run.
            if memory.address != previous_end:
                tail = b""
                run_start = memory.address
            previous_end = memory.address + memory.size
            following = ranges[number + 1] if number + 1 < len(ranges) else None
            run_ends = following is None or following.address != previous_end
            offset = 0
            while offset < memory.size and (limit is None or len(names) < limit):
                handle.seek(memory.rva + offset)
                piece = handle.read(min(chunk, memory.size - offset))
                if len(piece) != min(chunk, memory.size - offset):
                    raise DumpError(f"the dump ends inside the range at {memory.address:#x}")
                low = (tail + piece).lower()
                base = memory.address + offset - len(tail)
                offset += len(piece)
                final = run_ends and offset >= memory.size

                def report(at, name, unit, base=base, start=memory.address):
                    address = base + at
                    region = region_of(address)
                    region = start if region is None else region
                    stats["hits"] += 1
                    stats[ENCODING[unit]] += 1
                    entry = names.get(name)
                    if entry is None:
                        names[name] = entry = [address, 0, set(), region]
                    entry[1] += 1
                    entry[2].add(unit)
                    by_region[region][0] += 1
                    by_region[region][1].add(name)

                find_names(low, len(tail), final, report, base == run_start)
                tail = low[-CARRY:]
                done += len(piece)
                if progress:
                    progress(done, stats["bytes"])
    stats["names"] = len(names)
    stats["garment"] = sum(1 for n in names if n.startswith("garment_"))
    stats["costume"] = sum(1 for n in names if n.startswith("costume_"))
    stats["mr1"] = sum(1 for n in names if re.search(r"_mr1(_|$)", n))
    stats["fr1"] = sum(1 for n in names if re.search(r"_fr1(_|$)", n))
    places = []
    for key, (hits, distinct) in sorted(by_region.items(), key=lambda kv: -kv[1][0])[:20]:
        places.append((key, hits, len(distinct), _describe(key, regions, modules)))
    return names, stats, places


def _bisect(values, value):
    """The index of the last item <= value, or -1."""
    low, high = 0, len(values)
    while low < high:
        middle = (low + high) // 2
        if values[middle] <= value:
            low = middle + 1
        else:
            high = middle
    return low - 1


class Memory:
    """The dump's memory by virtual address, read piece by piece."""

    def __init__(self, handle, ranges, regions):
        self.handle = handle
        self.ranges = sorted(ranges, key=lambda r: r.address)
        self.starts = [r.address for r in self.ranges]
        self.regions = regions
        self.bases = [r.base for r in regions]
        self.extents = {}
        for region in regions:
            base = region.allocation_base or region.base
            low, high = self.extents.get(base, (base, base))
            self.extents[base] = (min(low, region.base), max(high, region.base + region.size))

    def read(self, address, size):
        """Up to `size` bytes at `address` (fewer at the end of its range), or None."""
        index = _bisect(self.starts, address)
        if index < 0:
            return None
        memory = self.ranges[index]
        if address >= memory.address + memory.size:
            return None
        self.handle.seek(memory.rva + address - memory.address)
        return self.handle.read(min(size, memory.address + memory.size - address))

    def text(self, address, most=256):
        """The zero-ended single-byte text at `address`, as bytes, or None."""
        data = self.read(address, most)
        return None if data is None else data.split(b"\0", 1)[0]

    def allocation(self, address):
        """[low, high) of the allocation holding `address`, from the memory info, else its range."""
        index = _bisect(self.bases, address)
        if index >= 0 and address < self.regions[index].base + self.regions[index].size:
            return self.extents[self.regions[index].allocation_base or self.regions[index].base]
        index = _bisect(self.starts, address)
        if index >= 0 and address < self.ranges[index].address + self.ranges[index].size:
            return self.ranges[index].address, self.ranges[index].address + self.ranges[index].size
        return None

    def chunks(self, low, high, size=64 << 20, overlap=8):
        """(address, bytes) over the dumped memory in [low, high), each chunk running `overlap`
        bytes into the next so that nothing that short is cut."""
        for memory in self.ranges:
            end = min(memory.address + memory.size, high)
            at = max(memory.address, low)
            while at < end:
                count = min(size, end - at)
                self.handle.seek(memory.rva + at - memory.address)
                yield at, self.handle.read(min(count + overlap, memory.address + memory.size - at))
                at += count


def group_slots(memory, at):
    """The full slots of the name table's group at `at`, as [(key, name bytes, pointer)], or None
    when no group of the table is there."""
    block = memory.read(at, GROUP_BYTES)
    if not block or len(block) < GROUP_BYTES:
        return None
    slots = []
    for index, control in enumerate(block[:16]):
        if control & 0x80:
            if control not in EMPTY_CONTROLS:
                return None
            continue
        key, pad, pointer = struct.unpack_from("<IIQ", block, 16 + 16 * index)
        if pad or key & 0x7F != control:
            return None
        name = memory.text(pointer)
        if name is None:
            return None
        if joaat(name) != key and b"\\" not in name:
            return None
        slots.append((key, name, pointer))
    return slots


def find_table(memory, anchors):
    """The address of a group of the name table that points at one of `anchors` (addresses of
    names), or None."""
    targets = {struct.pack("<Q", a) for a in anchors}
    if not targets:
        return None
    pattern = re.compile(b"|".join(re.escape(t) for t in sorted(targets)))
    seen = set()
    for anchor in anchors:
        allocation = memory.allocation(anchor)
        if not allocation or allocation in seen:
            continue
        seen.add(allocation)
        for base, data in memory.chunks(*allocation):
            for match in pattern.finditer(data):
                pointer_at = base + match.start()
                if pointer_at % 8:
                    continue
                for index in range(16):
                    group = pointer_at - 8 - 16 - 16 * index
                    if group % 16 == 0 and group_slots(memory, group) is not None:
                        return group
    return None


def walk_table(memory, group):
    """(first group, groups, slots) of the table holding the group at `group`."""
    first = group
    while group_slots(memory, first - GROUP_BYTES) is not None:
        first -= GROUP_BYTES
    slots, at = [], first
    while True:
        found = group_slots(memory, at)
        if found is None:
            break
        slots.extend(found)
        at += GROUP_BYTES
    return first, (at - first) // GROUP_BYTES, slots


def read_table(path, chunk=16 << 20, progress=None):
    """The clothing names of the game's name table; returns (names, stats, places) as scan does,
    or None when no table is found next to the first names found as text."""
    found, _, _ = scan(path, chunk, progress, limit=ANCHORS)
    anchors = sorted(entry[0] for entry in found.values())
    with open(path, "rb") as handle:
        streams = read_directory(handle)
        ranges = [r for r in read_ranges(handle, streams) if r.size]
        regions = read_regions(handle, streams)
        modules = read_modules(handle, streams)
        memory = Memory(handle, ranges, regions)
        group = find_table(memory, anchors)
        if group is None:
            return None
        first, groups, slots = walk_table(memory, group)
        names = {}
        stats = collections.Counter()
        stats["ranges"] = len(ranges)
        stats["bytes"] = sum(r.size for r in ranges)
        stats["table_groups"] = groups
        stats["table_names"] = len(slots)
        by_region = collections.defaultdict(lambda: [0, set()])
        for key, raw, pointer in slots:
            name = raw.decode("latin-1").lower()
            if not name.startswith(("garment_", "costume_")):
                continue
            if not NAME.fullmatch(name):
                stats["table_refused"] += 1
                continue
            allocation = memory.allocation(pointer)
            region = allocation[0] if allocation else pointer
            names[name] = [pointer, 1, {1}, region]
            stats["hits"] += 1
            stats["ascii"] += 1
            by_region[region][0] += 1
            by_region[region][1].add(name)
        allocation = memory.allocation(first)
        stats["table_allocation"] = allocation[0] if allocation else first
    stats["names"] = len(names)
    stats["garment"] = sum(1 for n in names if n.startswith("garment_"))
    stats["costume"] = sum(1 for n in names if n.startswith("costume_"))
    stats["mr1"] = sum(1 for n in names if re.search(r"_mr1(_|$)", n))
    stats["fr1"] = sum(1 for n in names if re.search(r"_fr1(_|$)", n))
    places = [
        (key, hits, len(distinct), _describe(key, regions, modules))
        for key, (hits, distinct) in sorted(by_region.items(), key=lambda kv: -kv[1][0])[:20]
    ]
    return names, stats, places


TYPES ={0x20000: "private", 0x40000: "mapped", 0x1000000: "image"}


def _describe(address, regions, modules):
    for module in modules:
        if module.base <= address < module.base + module.size:
            return f"in {module.name}"
    for region in regions:
        if (region.allocation_base or region.base) == address:
            return f"{TYPES.get(region.type, hex(region.type))}, protect {region.protect:#x}"
    return ""


def write(names, stats, places, out, seconds):
    with open(out, "w", encoding="ascii", newline="\n") as handle:
        handle.write("name\tjoaat\taddress\tregion_base\thits\tencodings\n")
        for name in sorted(names):
            address, hits, units, region = names[name]
            encodings = "+".join(ENCODING[u] for u in sorted(units))
            handle.write(
                f"{name}\t0x{joaat(name):08X}\t0x{address:X}\t0x{region:X}\t{hits}\t{encodings}\n"
            )
    lines = [f"memory ranges: {stats['ranges']}, {stats['bytes']:,} bytes, read in {seconds:.0f} s"]
    if stats["table_groups"]:
        lines.append(
            f"name table: {stats['table_groups']:,} groups ({stats['table_groups'] * 16:,} slots), "
            f"{stats['table_names']:,} names, in the allocation at 0x{stats['table_allocation']:X}; "
            f"clothing names not [a-z0-9_]: {stats['table_refused']}"
        )
    else:
        lines.append("names found as text (no name table)")
    lines += [
        f"hits: {stats['hits']:,} ({stats['ascii']:,} single-byte, {stats['utf16']:,} UTF-16)",
        f"distinct names: {stats['names']:,} (garment {stats['garment']:,}, costume "
        f"{stats['costume']:,}; marked mr1 {stats['mr1']:,}, fr1 {stats['fr1']:,})",
        "regions with the most hits (allocation base, hits, distinct names, what it is):",
    ]
    lines += [f"  0x{key:X}\t{hits}\t{distinct}\t{what}" for key, hits, distinct, what in places]
    summary = "\n".join(lines) + "\n"
    with open(out + ".summary.txt", "w", encoding="utf-8", newline="\n") as handle:
        handle.write(summary)
    return summary


def main(argv=None):
    parser = argparse.ArgumentParser(description="Clothing item names from a full memory dump.")
    parser.add_argument("dump", help="the .dmp file (taken with full memory)")
    parser.add_argument("-o", "--out", help="the TSV to write; item-names.tsv beside the dump")
    parser.add_argument("--chunk-mib", type=int, default=16, help="bytes read at a time, in MiB")
    parser.add_argument("--text-only", action="store_true", help="names found as text, not the name table")
    args = parser.parse_args(argv)
    out = args.out or os.path.join(os.path.dirname(os.path.abspath(args.dump)), "item-names.tsv")
    started = time.monotonic()
    last = [0]

    def progress(done, total):
        if done - last[0] >= 1 << 30 or done == total:
            last[0] = done
            print(f"  {done / (1 << 30):.1f} / {total / (1 << 30):.1f} GiB", file=sys.stderr)

    chunk = max(1, args.chunk_mib) << 20
    try:
        result = None if args.text_only else read_table(args.dump, chunk, progress)
        if result is None:
            if not args.text_only:
                print("no name table found: the names found as text over the whole dump", file=sys.stderr)
            result = scan(args.dump, chunk, progress)
        names, stats, places = result
    except (DumpError, OSError, struct.error) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    print(write(names, stats, places, out, time.monotonic() - started), end="")
    print(f"written: {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
