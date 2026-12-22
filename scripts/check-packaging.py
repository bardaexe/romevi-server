#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Checks that the server package takes every example file, without building a package.

    python scripts/check-packaging.py        exits 1 on a file the packer would refuse

`scripts/Package-Server.ps1` stops at an example file whose type is not in its `$allowed` list.
This reads that list from the script and compares every file git tracks under
`examples/resources` with it. A `.keep` file only holds an empty folder and has no type.
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PACKER = ROOT / "scripts" / "Package-Server.ps1"
EXAMPLES = "examples/resources"
FOLDER_HOLDER = ".keep"


def allowed_types(script: str) -> set[str]:
    """The file types the packer's one `$allowed` list names."""
    lists = re.findall(r"^\s*\$allowed = ('[^']+'(?:,\s*'[^']+')*)", script, re.MULTILINE)
    if len(lists) != 1:
        raise SystemExit(f"check-packaging: {len(lists)} $allowed lists in {PACKER.name}, not one")
    return set(re.findall(r"'([^']+)'", lists[0]))


def tracked_examples() -> list[str]:
    """Every file git tracks under the examples (`-z`: names with special characters as is)."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--", EXAMPLES], cwd=ROOT, check=True, capture_output=True
    )
    return [name for name in listed.stdout.decode("utf-8").split("\0") if name]


def main() -> int:
    allowed = allowed_types(PACKER.read_text(encoding="utf-8"))
    files = tracked_examples()
    if not files:
        print(f"check-packaging: git tracks no file under {EXAMPLES}")
        return 1
    refused = [
        name
        for name in files
        if Path(name).name != FOLDER_HOLDER and Path(name).suffix.lower() not in allowed
    ]
    for name in refused:
        print(f"{name}: {PACKER.name} does not take this file type (its $allowed list)")
    if refused:
        print(f"check-packaging: {len(refused)} problem(s)")
        return 1
    print("check-packaging: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
