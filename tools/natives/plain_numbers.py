#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""List the arguments the game's natives read as whole numbers.

    python tools/natives/plain_numbers.py <minidump of the running game> [--check]

Writes crates/romevi-natives/data/plain-numbers.tsv: for each native resources may call, a bit for
every argument cell its handler loads as a whole number of 4 bytes or fewer and in no other way.
`--check` writes nothing and fails when the file would differ. Needs capstone and a full memory dump
of the supported build. Run it again after a change to natives.tsv or to the supported build.

What counts is the handler's code alone, never how a row is labelled. A handler gets the call's record
in rcx: `[rcx]` is the argument cells, `[rcx + 8]` the result cells, `[rcx + 0x10]` their count. Every
path of the handler is walked, and every function it hands the record or the cells on to; where the
two live is followed through registers and the stack. Whatever cannot be followed leaves the whole
native out, and so does a cell that is never seen loaded.
"""
import argparse
import bisect
import mmap
import re
import struct
import sys
from pathlib import Path

from capstone import CS_ARCH_X86, CS_MODE_64, Cs
from capstone.x86 import X86_OP_IMM, X86_OP_MEM, X86_OP_REG

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / "crates/romevi-natives/data/natives.tsv"
LIST = ROOT / "crates/romevi-natives/data/plain-numbers.tsv"
SUPPORTED = ROOT / "crates/romevi-game/src/image/image.rs"
# The runtime names its copy of the game by the first digits of the executable's BLAKE3.
COPY_NAME = re.compile(r"-image-([0-9a-f]{16})\.dll$")

CELL_BYTES = 8
NUMBER_BYTES = 4
TWO_CELLS = {"Entity", "Ped", "Vehicle", "Object", "Pickup", "Vector3"}
# How far the walk goes before a native is given up: calls deep, instructions, states at one place.
MAX_DEPTH, MAX_STEPS, MAX_STATES = 6, 20000, 64
# The stack slots after the shadow space, where a caller puts its fifth and later arguments.
STACK_ARGUMENTS = range(0x20, 0x60)
# Minidump streams (minidumpapiset.h).
MODULE_LIST, MEMORY64_LIST = 4, 9

VOLATILE = ("rax", "rcx", "rdx", "r8", "r9", "r10", "r11")
ARGUMENTS = ("rcx", "rdx", "r8", "r9")
FULL = {f"r{n}{part}": f"r{n}" for n in range(8, 16) for part in ("", "d", "w", "b")}
for full, parts in {
    "rax": "eax ax al ah", "rbx": "ebx bx bl bh", "rcx": "ecx cx cl ch", "rdx": "edx dx dl dh",
    "rsi": "esi si sil", "rdi": "edi di dil", "rbp": "ebp bp bpl", "rsp": "esp sp spl",
}.items():
    FULL.update({part: full for part in [full, *parts.split()]})


class Game:
    """The game's image out of a minidump."""

    def __init__(self, path):
        with open(path, "rb") as file:
            dump = mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ)
        _, _, count, directory = struct.unpack_from("<4sIII", dump, 0)
        streams = dict(
            (kind, at)
            for kind, _, at in (struct.unpack_from("<III", dump, directory + 12 * n) for n in range(count))
        )
        self.base, size, self.blake3 = self.module(dump, streams[MODULE_LIST])
        self.bytes = self.image(dump, streams[MEMORY64_LIST], size)
        header = struct.unpack_from("<I", self.bytes, 0x3C)[0]
        # The exception directory: one record of three offsets a function.
        at, length = struct.unpack_from("<II", self.bytes, header + 24 + 112 + 8 * 3)
        self.functions = [struct.unpack_from("<II", self.bytes, at + 12 * n) for n in range(length // 12)]
        self.starts = [start for start, _ in self.functions]
        self.decoder = Cs(CS_ARCH_X86, CS_MODE_64)
        self.decoder.detail = True
        self.decoded = {}

    @staticmethod
    def module(dump, at):
        for n in range(struct.unpack_from("<I", dump, at)[0]):
            base, size, _, _, name = struct.unpack_from("<QIIII", dump, at + 4 + 108 * n)
            length = struct.unpack_from("<I", dump, name)[0]
            found = COPY_NAME.search(dump[name + 4 : name + 4 + length].decode("utf-16le"))
            if found:
                return base, size, found[1]
        sys.exit("the dump has no copy of the game")

    def image(self, dump, at, size):
        image = bytearray(size)
        count, offset = struct.unpack_from("<QQ", dump, at)
        for n in range(count):
            start, length = struct.unpack_from("<QQ", dump, at + 16 + 16 * n)
            low, high = max(start, self.base), min(start + length, self.base + size)
            if low < high:
                image[low - self.base : high - self.base] = dump[offset + low - start : offset + high - start]
            offset += length
        return bytes(image)

    def function(self, at):
        """The function `at` is in, or none (a small one has no record)."""
        n = bisect.bisect_right(self.starts, at) - 1
        return self.functions[n] if n >= 0 and at < self.functions[n][1] else None

    def instruction(self, at):
        if at not in self.decoded:
            self.decoded[at] = next(self.decoder.disasm(self.bytes[at : at + 16], self.base + at, 1), None)
        return self.decoded[at]


class Walk:
    """How one handler loads its argument cells."""

    def __init__(self, game, handler):
        self.game = game
        # (offset from the first cell, bytes) of every load; the cells used as an address themselves.
        self.loads, self.followed = [], set()
        # Something could not be followed.
        self.open = False
        self.seen = set()
        self.function(handler, {"rcx": ("record", 0), "rsp": ("stack", 0)}, MAX_DEPTH)

    def plain(self, cell):
        """Whether `cell` is loaded, and only as a whole number from its first byte."""
        low = cell * CELL_BYTES
        loads = [(at, size) for at, size in self.loads if at < low + CELL_BYTES and at + size > low]
        numbers = all(at == low and size <= NUMBER_BYTES for at, size in loads)
        return not self.open and bool(loads) and numbers and cell not in self.followed

    def function(self, entry, state, depth):
        key = (entry, frozenset(state.items()))
        if key in self.seen or self.open:
            return
        self.seen.add(key)
        if depth < 0:
            self.open = True
            return
        waiting, been, steps = [(entry, state)], {}, 0
        while waiting and not self.open:
            at, state = waiting.pop()
            while at is not None and not self.open:
                steps += 1
                states = been.setdefault(at, set())
                now = frozenset(state.items())
                if now in states:
                    break
                states.add(now)
                if steps > MAX_STEPS or len(states) > MAX_STATES:
                    self.open = True
                    break
                at = self.step(at, state, waiting, depth)

    def step(self, at, state, waiting, depth):
        """One instruction; where the walk goes on, or none at the end of a path."""
        code = self.game.instruction(at)
        if code is None:
            self.open = True
            return None
        name, after = code.mnemonic, at + code.size
        loaded = self.memory(code, state)
        if name in ("ret", "int3", "ud2"):
            return None
        if name in ("call", "jmp"):
            return self.leave(code, at, after, state, depth)
        if name[0] == "j":
            waiting.append((code.operands[0].imm - self.game.base, dict(state)))
            return after
        self.registers(code, state, loaded)
        return after

    def register(self, code, operand):
        return FULL.get(code.reg_name(operand.reg)) if operand.type == X86_OP_REG else None

    def memory(self, code, state):
        """Takes note of the instruction's memory operands. What it loads, if that is followed."""
        loaded, name = None, code.mnemonic
        for n, operand in enumerate(code.operands):
            if operand.type != X86_OP_MEM:
                continue
            place = operand.mem
            base = state.get(FULL.get(code.reg_name(place.base))) if place.base else None
            index = state.get(FULL.get(code.reg_name(place.index))) if place.index else None
            kinds = {value[0] for value in (base, index) if value}
            if kinds & {"cells", "record"} and place.index:
                self.open = True
            elif name == "lea":
                if base and base[0] != "number" and not place.index:
                    loaded = (base[0], base[1] + place.disp)
            elif base and base[0] == "cells":
                where = base[1] + place.disp
                if n == 0 and name.startswith(("mov", "vmov")):
                    continue
                self.loads.append((where, operand.size))
                if name == "mov":
                    loaded = ("number", where // CELL_BYTES)
            elif base and base[0] == "record":
                if base[1] + place.disp == 0 and n == 1:
                    if name != "mov" or operand.size != CELL_BYTES:
                        self.open = True
                    loaded = ("cells", 0)
            elif base and base[0] == "stack" and not place.index:
                loaded = self.stack(code, n, ("slot", base[1] + place.disp), state) or loaded
            elif base and base[0] == "number" and not place.index:
                self.followed.add(base[1])
            elif n == 0 and name == "mov" and len(code.operands) > 1:
                value = state.get(self.register(code, code.operands[1]))
                if value and value[0] in ("cells", "record"):
                    self.open = True
        return loaded

    def stack(self, code, n, slot, state):
        if code.mnemonic != "mov":
            return None
        whole = code.operands[n].size == CELL_BYTES
        if n == 1:
            return state.get(slot) if whole else None
        value = state.get(self.register(code, code.operands[1])) if whole else None
        state.pop(slot, None)
        if value:
            state[slot] = value
        return None

    def leave(self, code, at, after, state, depth):
        """A call, or a jump, which may leave the function."""
        operand = code.operands[0]
        to = operand.imm - self.game.base if operand.type == X86_OP_IMM else None
        inside = self.game.function(at)
        if code.mnemonic == "jmp" and to is not None:
            if inside is None and abs(to - at) < 0x400:
                return to
            if inside and to != inside[0] and self.game.function(to) == inside:
                return to
        ours = lambda value: value is not None and value[0] in ("cells", "record")
        slots = [(key[1], value) for key, value in state.items() if isinstance(key, tuple) and ours(value)]
        given = {name: state[name] for name in ARGUMENTS if ours(state.get(name))}
        top = state.get("rsp", ("stack", 0))[1]
        if code.mnemonic == "call" and any(slot - top in STACK_ARGUMENTS for slot, _ in slots):
            self.open = True
        if slots and any((state.get(name) or ("",))[0] == "stack" for name in ARGUMENTS):
            self.open = True
        if given and to is None:
            self.open = True
        elif given:
            self.function(to, dict(given), depth - 1)
        if code.mnemonic == "jmp":
            # A jump table, with the record or the cells still to be read after it.
            if to is None and any(ours(value) for value in state.values()):
                self.open = True
            return None
        for name in VOLATILE:
            state.pop(name, None)
        return after

    def registers(self, code, state, loaded):
        name, operands = code.mnemonic, code.operands
        target = self.register(code, operands[0]) if operands else None
        if name == "push":
            top = state.get("rsp", ("stack", 0))[1] - CELL_BYTES
            state["rsp"] = ("stack", top)
            if state.get(target):
                state[("slot", top)] = state[target]
        elif name == "pop":
            top = state.get("rsp", ("stack", 0))[1]
            state["rsp"] = ("stack", top + CELL_BYTES)
            self.set(state, target, state.get(("slot", top)))
        elif target and name not in ("cmp", "test", "bt"):
            self.write(code, state, target, loaded)

    @staticmethod
    def set(state, target, value):
        state.pop(target, None)
        if target and value:
            state[target] = value

    def write(self, code, state, target, loaded):
        name, operands = code.mnemonic, code.operands
        held = state.get(target)
        source = state.get(self.register(code, operands[1])) if len(operands) > 1 else None
        ours = [value for value in (held, source) if value and value[0] in ("cells", "record")]
        if name in ("mov", "lea") and loaded:
            state[target] = loaded
        elif name == "mov":
            whole = operands[0].size == CELL_BYTES
            number = source and source[0] == "number" and operands[0].size >= NUMBER_BYTES
            self.set(state, target, source if whole or number else None)
        elif name in ("add", "sub") and operands[1].type == X86_OP_IMM and held and held[0] != "number":
            sign = 1 if name == "add" else -1
            state[target] = (held[0], held[1] + sign * operands[1].imm)
        else:
            if ours and (name.startswith("cmov") or name == "xchg" or held in ours and name not in (
                "xor", "movzx", "movsxd", "movabs", "lea")):
                self.open = True
            if target != "rsp":
                state.pop(target, None)


def supported():
    """The BLAKE3 of the supported executable, as the framework has it."""
    found = re.search(r"SUPPORTED_BLAKE3: \[u8; 32\] = \[(.*?)\];", SUPPORTED.read_text("utf-8"), re.S)
    return "".join(re.findall(r"0x([0-9a-f]{2})", found[1]))


def listed(game):
    lines = []
    for row in TABLE.read_text("utf-8").splitlines():
        columns = row.split("\t")
        if row.startswith("#") or columns[8] or columns[3].startswith("_0x"):
            continue
        kinds = [parameter.split(":")[1] for parameter in columns[6].split(",") if parameter]
        if "int" not in kinds:
            continue
        walk, cell, plain = Walk(game, int(columns[1], 16)), 0, 0
        for kind in kinds:
            if kind == "int" and walk.plain(cell):
                plain |= 1 << cell
            cell += 2 if kind in TWO_CELLS else 1
        if plain:
            lines.append(f"{columns[0]}\t{columns[1]}\t{plain:X}\n")
    return sorted(lines)


def main():
    arguments = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    arguments.add_argument("dump", type=Path)
    arguments.add_argument("--check", action="store_true")
    arguments = arguments.parse_args()
    game, blake3 = Game(arguments.dump), supported()
    if not blake3.startswith(game.blake3):
        sys.exit("the dump is not of the supported build")
    lines = listed(game)
    text = f"""# The arguments the game's natives read as whole numbers. Generated by
# tools/natives/plain_numbers.py from the handlers' own code: do not edit.
# hash	rva	a bit for each argument cell, all hexadecimal
build	{blake3}
""" + "".join(lines)
    cells = sum(int(line.split("\t")[2], 16).bit_count() for line in lines)
    print(f"{cells} arguments of {len(lines)} natives")
    if arguments.check:
        sys.exit(0 if LIST.read_text("utf-8").replace("\r\n", "\n") == text else "plain-numbers.tsv is not up to date")
    LIST.write_text(text, "utf-8", newline="\n")


if __name__ == "__main__":
    main()
