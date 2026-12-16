#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Checks that no test was lost while code moved: every test of
docs/design/refactor/tests-before.txt still exists, by its own name (the module path in front of
it may change when its module moves).

    cargo test --workspace --locked -q -- --list 2>/dev/null | python scripts/check-tests.py

A test that was renamed or merged on purpose is listed in docs/design/refactor/tests-renamed.txt
as `old name -> new name` (or `old name -> (removed: why)`).
"""

from __future__ import annotations

import collections
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BEFORE = ROOT / "docs" / "design" / "refactor" / "tests-before.txt"
RENAMED = ROOT / "docs" / "design" / "refactor" / "tests-renamed.txt"


def last(name: str) -> str:
    return name.rsplit("::", 1)[-1].split(" - ")[-1]


def main() -> int:
    now = [line.rsplit(": ", 1)[0] for line in sys.stdin.read().splitlines() if line.endswith(": test")]
    if not now:
        print("check-tests: no test list on stdin")
        return 1
    have = collections.Counter(last(n) for n in now)
    renamed = {}
    if RENAMED.exists():
        for line in RENAMED.read_text(encoding="utf-8").splitlines():
            if "->" in line and not line.startswith("#"):
                old, new = (part.strip() for part in line.split("->", 1))
                renamed[last(old)] = new
    want = collections.Counter(last(n) for n in BEFORE.read_text(encoding="utf-8").splitlines() if n)
    lost = []
    for name, count in sorted(want.items()):
        target = renamed.get(name)
        if target and target.startswith("(removed"):
            continue
        key = last(target) if target else name
        if have[key] < count:
            lost.append(f"{name} (before {count}, now {have[key]})")
    for item in lost:
        print(f"lost test: {item}")
    print(f"check-tests: {len(now)} tests now, {sum(want.values())} before, {len(lost)} lost")
    return 1 if lost else 0


if __name__ == "__main__":
    sys.exit(main())
