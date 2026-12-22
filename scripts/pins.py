#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Pins what the in-game code does, read from the source, so code can be moved without the game
to test it (docs/design/ARCHITECTURE.md, "Pins").

    python scripts/pins.py --check    compare with docs/design/refactor/pins/; exits 1 on a change
    python scripts/pins.py --write    rewrite the pins (only in a commit that changes one on purpose,
                                      and say why in its message)

Text pins written here (the Rust pins, layouts, wire and config, are tests in their crates):

- natives.txt: for each function of romevi-client, the natives it names in order, with the
  number of arguments when the call is written out (`NAME/3`). Checked: the multiset over the
  crate is equal (functions may be moved, renamed and split); per-function changes are shown.
- frame.txt: the steps of the client's per-frame schedule, in order. Checked: equal.
- game-constants.txt: per file of romevi-game, every hex number, byte string, byte array and
  `const` value. Checked: the multiset over the crate is equal.
- exports.txt: every `no_mangle` and `export_name` function with its signature. Checked: equal.
- unsafe.txt: per crate, the number of `unsafe` blocks, `unsafe fn` and `unsafe impl`, and the
  text of every `// SAFETY:` comment. Checked: equal.
- statics.txt: every `static` of romevi-client and romevi-game, with its type and first value.
  Checked: the multiset is equal.
- pluto.txt: the vendored Pluto sources (crates/romevi-pluto/pluto/): the upstream commit its
  UPSTREAM.md names, the number of files, and one SHA-256 over the sorted paths and contents of
  every file but UPSTREAM.md. Checked: equal, so a changed vendored file fails.
"""

from __future__ import annotations

import collections
import difflib
import hashlib
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rustscan  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
PINS = ROOT / "docs" / "design" / "refactor" / "pins"
CLIENT = ROOT / "crates" / "romevi-client"
GAME = ROOT / "crates" / "romevi-game"
# Where the client's per-frame schedule lives, first found wins, and its function.
FRAME = [("src/frame/schedule.rs", "tick")]

NATIVE = re.compile(r'"(_?[A-Z][A-Z0-9_]{2,})"')
# A call names its native as text (`"NAME"`), by a constant (`NAME`), or through the macro that
# finds it once (`native!("NAME")`, `native!(NAME)`): all three read the same, as `NAME`.
NAMED = r'"?_?[A-Z][A-Z0-9_]{2,}"?'
CALL = re.compile(
    r"\.(?:run|call|bool|int|float|vector|entity|first)\(\s*"
    rf"(?:native!\(\s*(?P<macro>{NAMED})\s*\)|(?P<plain>{NAMED}))"
    r"\s*,\s*&\["
)


def named(call: re.Match) -> str:
    """The group of a CALL match that holds the native's name, however it is written."""
    return "macro" if call.group("macro") else "plain"


def norm(s: str) -> str:
    return re.sub(r"\s+", " ", s).strip()


def source_files(crate: Path) -> list[Path]:
    return [p for p in rustscan.rust_files(crate) if not rustscan.is_test_file(p.relative_to(crate))]


def code_of(path: Path, keep_strings: bool) -> str:
    text = rustscan.read(path)
    masked = rustscan.mask(text)
    if not keep_strings:
        return rustscan.without_tests(masked)
    kept = list(rustscan.mask(text, keep_strings=True))
    for a, b in rustscan.test_spans(masked):
        for k in range(a, b):
            if kept[k] != "\n":
                kept[k] = " "
    return "".join(kept)


def array_len(code: str, open_at: int) -> int:
    depth, count, empty = 0, 0, True
    for j in range(open_at, len(code)):
        ch = code[j]
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
            if depth == 0:
                return 0 if empty else count + 1
        elif ch == "," and depth == 1:
            count += 1
        elif not ch.isspace() and depth >= 1:
            empty = False
    return count


def natives() -> list[str]:
    lines = []
    for path in source_files(CLIENT):
        code = code_of(path, keep_strings=True)
        rel = path.relative_to(CLIENT).as_posix()
        fns = rustscan.functions(code)
        # Innermost function owning each position.
        for fn in fns:
            inner = [f for f in fns if f is not fn and fn.open < f.start < fn.end]
            names = []
            calls = {m.start(named(m)): m for m in CALL.finditer(code, fn.open, fn.end)}
            for m in NATIVE.finditer(code, fn.open, fn.end):
                if any(f.open < m.start() < f.end for f in inner):
                    continue
                call = calls.get(m.start())
                if call:
                    names.append(f"{m.group(1)}/{array_len(code, call.end() - 1)}")
                else:
                    names.append(m.group(1))
            for cm in calls.values():
                name = cm.group(named(cm))
                if not name.startswith('"') and not any(f.open < cm.start() < f.end for f in inner):
                    names.append(f"{name}/{array_len(code, cm.end() - 1)}")
            if names:
                lines.append(f"{rel}::{fn.name}: {' '.join(names)}")
    return lines


def frame() -> list[str]:
    for rel, name in FRAME:
        path = CLIENT / rel
        if not path.exists():
            continue
        code = code_of(path, keep_strings=False)
        for fn in rustscan.functions(code):
            if fn.name != name:
                continue
            body = code[fn.open : fn.end]
            steps = []
            for m in re.finditer(r"((?:[A-Za-z_][A-Za-z0-9_]*::)*[A-Za-z_][A-Za-z0-9_]*)\s*\(", body):
                path_ = m.group(1).split("::")
                if path_[-1] in ("Some", "Ok", "Err", "new", "get_or_init", "is_some", "as_ref", "and_then", "map", "iter", "filter", "cloned", "collect", "status", "in_world", "entities", "others", "sample_age", "now", "PlayerId", "guests", "overdue", "offline"):
                    continue
                if path_[0] in ("crate", "romevi_game") or len(path_) == 1:
                    steps.append("::".join(path_[-2:]))
            return [f"{rel}::{name}"] + steps
    return ["(schedule not found)"]


HEX = re.compile(r"\b0x[0-9A-Fa-f_]+(?:u8|u16|u32|u64|usize|i32|i64|isize)?\b")
CONST = re.compile(r"\bconst\s+([A-Z_][A-Z0-9_]*)\s*:\s*([^=;]+?)\s*=\s*([^;]+);", re.S)
BYTES = re.compile(r'(?<!\w)b"[^"]*"')


def game_constants() -> list[str]:
    lines = []
    for path in source_files(GAME):
        rel = path.relative_to(GAME).as_posix()
        code = code_of(path, keep_strings=True)
        items = [m.group(0).replace("_", "") for m in HEX.finditer(code)]
        items += [m.group(0) for m in BYTES.finditer(code)]
        items += [f"const {m.group(1)}: {norm(m.group(2))} = {norm(m.group(3))}" for m in CONST.finditer(code)]
        for item in items:
            lines.append(f"{rel}: {item}")
    return lines


EXPORT = re.compile(r"#\[(?:unsafe\()?(?:no_mangle|export_name\s*=\s*\"[^\"]*\")\)?\]")


def exports() -> list[str]:
    lines = []
    for crate in rustscan.crates(ROOT):
        for path in source_files(crate):
            text = rustscan.read(path)
            code = rustscan.mask(text, keep_strings=True)
            for m in EXPORT.finditer(code):
                brace = code.find("{", m.end())
                semi = code.find(";", m.end())
                end = min(x for x in (brace, semi) if x >= 0)
                # Paths inside the crate are left out, so a moved type keeps the pin.
                sig = re.sub(r"\bcrate::(?:[A-Za-z_][A-Za-z0-9_]*::)*", "", norm(code[m.end() : end]))
                lines.append(f"{crate.name}: {norm(m.group(0))} {sig}")
    return sorted(lines)


SAFETY = re.compile(r"//\s*SAFETY:(.*(?:\n\s*//(?!\s*SAFETY).*)*)")


def unsafe_pins() -> list[str]:
    lines = []
    for crate in rustscan.crates(ROOT):
        blocks = fns = impls = 0
        texts = []
        for path in sorted(crate.rglob("*.rs")):
            if "target" in path.relative_to(crate).parts:
                continue
            text = rustscan.read(path)
            code = rustscan.mask(text)
            blocks += len(re.findall(r"\bunsafe\s*\{", code))
            fns += len(re.findall(r"\bunsafe\s+(?:extern\s+\"[^\"]*\"\s+)?fn\b", rustscan.mask(text, True)))
            impls += len(re.findall(r"\bunsafe\s+impl\b", code))
            for m in SAFETY.finditer(text):
                body = " ".join(part.strip().lstrip("/").strip() for part in m.group(1).split("\n"))
                texts.append(norm(body))
        lines.append(f"{crate.name}: blocks {blocks}, unsafe fn {fns}, unsafe impl {impls}")
        for t in sorted(texts):
            lines.append(f"{crate.name}: SAFETY: {t}")
    return lines


STATIC = re.compile(r"\bstatic\s+(mut\s+)?([A-Z_][A-Z0-9_]*)\s*:\s*([^=;]+?)\s*=\s*", re.S)


def statics() -> list[str]:
    lines = []
    for crate in (CLIENT, GAME):
        for path in source_files(crate):
            code = code_of(path, keep_strings=True)
            for m in STATIC.finditer(code):
                # The first value: up to the `;` that ends the item at depth 0.
                depth, j = 0, m.end()
                while j < len(code):
                    ch = code[j]
                    if ch in "([{":
                        depth += 1
                    elif ch in ")]}":
                        depth -= 1
                    elif ch == ";" and depth <= 0:
                        break
                    j += 1
                value = norm(code[m.end() : j])
                if len(value) > 200:
                    value = value[:200] + "..."
                mut = "mut " if m.group(1) else ""
                lines.append(f"{crate.name}: static {mut}{m.group(2)}: {norm(m.group(3))} = {value}")
    return sorted(lines)


# The vendored Pluto sources, and the file of ours among them that the hash leaves out.
PLUTO = ROOT / "crates" / "romevi-pluto" / "pluto"
PLUTO_OURS = "UPSTREAM.md"
UPSTREAM_COMMIT = re.compile(r"^\| Commit \| `([0-9a-f]{40})` \|$", re.M)


def pluto() -> list[str]:
    # Sorted by the paths' text: paths themselves sort without regard to case on Windows only.
    files = sorted(p.relative_to(PLUTO).as_posix() for p in PLUTO.rglob("*") if p.is_file())
    files.remove(PLUTO_OURS)
    digest = hashlib.sha256()
    for file in files:
        name = file.encode("utf-8")
        content = (PLUTO / file).read_bytes()
        # Each file as its path, its length and its bytes, so no two trees hash alike.
        digest.update(name + b"\0" + str(len(content)).encode("ascii") + b"\0" + content)
    commit = UPSTREAM_COMMIT.search((PLUTO / PLUTO_OURS).read_text(encoding="utf-8"))
    return [
        f"upstream: {commit.group(1) if commit else 'unknown'}",
        f"files: {len(files)}",
        f"sha256: {digest.hexdigest()}",
    ]


# name, builder, how it is compared: "equal", "multiset" or "multiset-after-colon".
PINNED = [
    ("natives.txt", natives, "natives"),
    ("frame.txt", frame, "equal"),
    ("game-constants.txt", game_constants, "after-colon"),
    ("exports.txt", exports, "equal"),
    ("unsafe.txt", unsafe_pins, "equal"),
    ("statics.txt", statics, "equal"),
    ("pluto.txt", pluto, "equal"),
]


def multiset(lines: list[str], how: str) -> collections.Counter:
    if how == "natives":
        out = collections.Counter()
        for line in lines:
            out.update(line.split(": ", 1)[1].split())
        return out
    if how == "after-colon":
        return collections.Counter(line.split(": ", 1)[1] for line in lines)
    return collections.Counter(lines)


def main() -> int:
    mode = sys.argv[1] if len(sys.argv) > 1 else "--check"
    PINS.mkdir(parents=True, exist_ok=True)
    failed = False
    for name, build, how in PINNED:
        now = build()
        path = PINS / name
        if mode == "--write":
            path.write_text("\n".join(now) + "\n", encoding="utf-8", newline="\n")
            continue
        if not path.exists():
            print(f"pins: {name} is missing; write it with --write")
            failed = True
            continue
        before = path.read_text(encoding="utf-8").splitlines()
        if before == now:
            continue
        a, b = multiset(before, how), multiset(now, how)
        if how in ("natives", "after-colon") and a == b:
            print(f"pins: {name}: moved only (same multiset); refresh with --write when the move is done")
            continue
        failed = True
        print(f"pins: {name} changed:")
        for line in difflib.unified_diff(before, now, "before", "now", n=0, lineterm=""):
            print("  " + line)
        if how in ("natives", "after-colon"):
            print(f"  lost: {dict(a - b)}")
            print(f"  new:  {dict(b - a)}")
    if failed:
        print("pins: changed")
        return 1
    print("pins: ok" if mode != "--write" else f"pins: written to {PINS.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
