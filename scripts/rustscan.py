#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Reads Rust source as text, for the checks in this folder (check-layers.py, check-sizes.py,
pins.py). No build is needed.

- `mask(text)` blanks comments and the insides of string and character literals (newlines and
  lengths are kept), so braces and words found afterwards are code.
- `test_spans(masked)` finds `#[cfg(test)]` items (inline test modules and functions).
- `functions(masked)` finds every `fn` with a body: its name and its first and last line.
- `is_test_file(path)` says whether a file only holds tests by its name (`tests.rs`,
  `*_tests.rs`, `*_pins.rs`, anything under `tests/`).
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from pathlib import Path

IDENT = re.compile(r"[A-Za-z0-9_]")


def _is_ident(ch: str) -> bool:
    return bool(ch) and (ch.isalnum() or ch == "_")


def mask(text: str, keep_strings: bool = False) -> str:
    """Comments become spaces; string and char literal contents become spaces unless
    `keep_strings` (then only comments go). Quotes stay, so `"..."` keeps its place."""
    out = list(text)
    n = len(text)
    i = 0

    def blank(a: int, b: int) -> None:
        for k in range(a, min(b, n)):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        c = text[i]
        nxt = text[i + 1] if i + 1 < n else ""
        if c == "/" and nxt == "/":
            j = text.find("\n", i)
            j = n if j < 0 else j
            blank(i, j)
            i = j
            continue
        if c == "/" and nxt == "*":
            depth = 0
            j = i
            while j < n:
                if text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                    if depth == 0:
                        break
                else:
                    j += 1
            blank(i, j)
            i = j
            continue
        prev = text[i - 1] if i > 0 else ""
        # Raw strings: r"..", r#".."#, br"..", cr"..".
        m = re.match(r'(?:b|c)?r(#*)"', text[i:i + 70]) if c in "bcr" and not _is_ident(prev) else None
        if m:
            hashes = m.group(1)
            start = i + m.end()
            end_tok = '"' + hashes
            j = text.find(end_tok, start)
            j = n if j < 0 else j
            if not keep_strings:
                blank(start, j)
            i = j + len(end_tok)
            continue
        if c == '"' or (c in "bc" and nxt == '"' and not _is_ident(prev)):
            start = i + (2 if c != '"' else 1)
            j = start
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            if not keep_strings:
                blank(start, j)
            i = j + 1
            continue
        if c == "'" or (c == "b" and nxt == "'" and not _is_ident(prev)):
            q = i if c == "'" else i + 1
            if q + 1 < n and text[q + 1] == "\\":
                j = q + 2
                while j < n and text[j] != "'":
                    j += 1
                if not keep_strings:
                    blank(q + 1, j)
                i = j + 1
                continue
            if q + 2 < n and text[q + 2] == "'" and text[q + 1] != "'":
                if not keep_strings:
                    blank(q + 1, q + 2)
                i = q + 3
                continue
            i = q + 1  # a lifetime or a label
            continue
        i += 1
    return "".join(out)


def match_brace(masked: str, open_at: int) -> int:
    """Index of the `}` that closes the `{` at `open_at` (or len when unbalanced)."""
    depth = 0
    for j in range(open_at, len(masked)):
        ch = masked[j]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return j
    return len(masked)


def line_of(text: str, index: int) -> int:
    return text.count("\n", 0, index) + 1


CFG_TEST = re.compile(r"#\[cfg\(\s*(?:all\(\s*)?test\b[^\]]*\]")


def test_spans(masked: str) -> list[tuple[int, int]]:
    """(start, end) character spans of items under `#[cfg(test)]` that have a body
    (`mod x { .. }`, `fn x() { .. }`, `impl .. { .. }`), and of `mod x;` lines under it."""
    spans = []
    for m in CFG_TEST.finditer(masked):
        j = m.end()
        # Skip further attributes.
        while True:
            rest = masked[j:]
            stripped = rest.lstrip()
            j += len(rest) - len(stripped)
            if stripped.startswith("#["):
                close = masked.find("]", j)
                j = close + 1
                continue
            break
        brace = masked.find("{", j)
        semi = masked.find(";", j)
        # A field or an argument under the attribute (`#[cfg(test)] printed: Vec::new(),`)
        # ends at its comma.
        comma, depth = -1, 0
        item = re.match(r"(?:pub\b|fn\b|mod\b|impl\b|use\b|struct\b|enum\b|const\b|static\b|type\b|trait\b|unsafe\b|async\b|extern\b|macro_rules!)", masked[j:])
        if re.match(r"pub(?:\([^)]*\))?\s+[A-Za-z_][A-Za-z0-9_]*\s*:", masked[j:]):
            item = None  # a field: `#[cfg(test)] pub(super) printed: Vec<..>,`
        for k in range(j, len(masked) if item is None else j):
            ch = masked[k]
            if ch in "([":
                depth += 1
            elif ch in ")]":
                depth -= 1
            elif depth == 0 and ch in "{;":
                break
            elif depth == 0 and ch == ",":
                comma = k
                break
        if comma >= 0:
            spans.append((m.start(), comma + 1))
            continue
        if semi >= 0 and (brace < 0 or semi < brace):
            spans.append((m.start(), semi + 1))
            continue
        if brace < 0:
            continue
        spans.append((m.start(), match_brace(masked, brace) + 1))
    return spans


def without_tests(masked: str) -> str:
    """The masked text with `#[cfg(test)]` items blanked."""
    out = list(masked)
    for a, b in test_spans(masked):
        for k in range(a, b):
            if out[k] != "\n":
                out[k] = " "
    return "".join(out)


@dataclass
class Function:
    name: str
    start: int  # character index of `fn`
    open: int  # index of the body's `{`
    end: int  # index of the body's `}`
    first_line: int
    last_line: int

    @property
    def lines(self) -> int:
        return self.last_line - self.first_line + 1


FN = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)")


def functions(masked: str) -> list[Function]:
    """Every `fn` with a body, nested ones included, in source order."""
    found = []
    for m in FN.finditer(masked):
        j = m.end()
        depth = 0
        open_at = -1
        while j < len(masked):
            ch = masked[j]
            if ch in "([":
                depth += 1
            elif ch in ")]":
                depth -= 1
            elif depth == 0 and ch == ";":
                break
            elif depth == 0 and ch == "{":
                open_at = j
                break
            j += 1
        if open_at < 0:
            continue
        end = match_brace(masked, open_at)
        found.append(
            Function(
                m.group(1), m.start(), open_at, end, line_of(masked, m.start()), line_of(masked, end)
            )
        )
    return found


def is_single_match(masked: str, fn: Function) -> bool:
    """Whether a function's body is one `match` expression (a dispatch table)."""
    body = masked[fn.open + 1 : fn.end].strip()
    if not body.startswith("match ") and not body.startswith("match("):
        return False
    brace = masked.find("{", fn.open + 1 + masked[fn.open + 1 :].find("match"))
    close = match_brace(masked, brace)
    return masked[close + 1 : fn.end].strip() in ("", ";")


def is_test_file(path: Path) -> bool:
    name = path.name
    parts = path.parts
    return (
        name == "tests.rs"
        or name.endswith("_tests.rs")
        or name.endswith("_pins.rs")
        or "tests" in parts[:-1]
        or parts[:1] in (("benches",), ("examples",))
    )


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="replace")


def crates(root: Path) -> list[Path]:
    return sorted(p for p in (root / "crates").iterdir() if (p / "Cargo.toml").exists())


def rust_files(crate: Path) -> list[Path]:
    """The crate's sources under `src/` (not `tests/`, `examples/`, `build.rs`)."""
    return sorted((crate / "src").rglob("*.rs"))
