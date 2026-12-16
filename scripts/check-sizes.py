#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Checks the size rules of docs/design/ARCHITECTURE.md: how long a file and a function may be.

    python scripts/check-sizes.py            check every crate; exits 1 on a violation
    python scripts/check-sizes.py --prune    also drop exceptions that no longer apply, and lower
                                             each one to today's size (never raises one)
    python scripts/check-sizes.py --record   write today's violations as the exceptions (S0 only)

Limits (scripts/sizes/<crate>.toml may override them in `[limits]`):

- a source file: 500 lines of code (its `#[cfg(test)]` items, comments and blank lines not
  counted)
- a test file (`tests.rs`, `*_tests.rs`, `tests/**`): 900 lines
- a function: 70 lines; a function whose body is one `match`: 120 lines
- `lib.rs`, `main.rs` and `mod.rs`, tests not counted: 150 lines

`exempt` patterns (the ported GPL files, generated code) are not checked. `[[exception]]` entries
name a file (`what = "file"`) or a function (`what = "fn <name>"`) with the size it may have; a
violation passes only while it stays within that size, and an exception that no longer applies
must go (`--prune`). The lists may only get shorter.
"""

from __future__ import annotations

import fnmatch
import sys
import tomllib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rustscan  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
SIZES = ROOT / "scripts" / "sizes"
DEFAULTS = {"file": 500, "test_file": 900, "function": 70, "match_function": 120, "root": 150}
HEADER = """# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
#
# Size exceptions of {crate} for scripts/check-sizes.py. Entries may only be removed or lowered:
# run `python scripts/check-sizes.py --prune` after a change.
"""


def measure(crate: Path, limits: dict, exempt: list[str]) -> dict[tuple[str, str], tuple[int, int]]:
    """(path, what) -> (size, limit) for every violation in the crate."""
    found: dict[tuple[str, str], tuple[int, int]] = {}
    files = sorted(crate.rglob("*.rs"))
    for path in files:
        rel = path.relative_to(ROOT).as_posix()
        if "/target/" in rel or any(fnmatch.fnmatch(rel, pat) for pat in exempt):
            continue
        text = rustscan.read(path)
        masked = rustscan.mask(text)
        local = path.relative_to(crate)
        test_file = rustscan.is_test_file(local)
        if test_file:
            size, limit = text.count("\n") + 1, limits["test_file"]
            code = masked
        else:
            code = rustscan.without_tests(masked)
            size = sum(1 for line in code.splitlines() if line.strip())
            root = path.name in ("lib.rs", "main.rs", "mod.rs")
            limit = limits["root"] if root else limits["file"]
        if size > limit:
            found[(rel, "file")] = (size, limit)
        if test_file:
            continue
        for fn in rustscan.functions(code):
            fl = limits["match_function"] if rustscan.is_single_match(code, fn) else limits["function"]
            if fn.lines > fl:
                key = (rel, f"fn {fn.name}")
                old = found.get(key)
                if old is None or old[0] < fn.lines:
                    found[key] = (fn.lines, fl)
    return found


def load(crate: Path) -> dict:
    path = SIZES / f"{crate.name}.toml"
    if not path.exists():
        return {"limits": {}, "exempt": [], "exception": []}
    return tomllib.loads(path.read_text(encoding="utf-8"))


def quote(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def write(crate: Path, config: dict, exceptions: list[dict]) -> None:
    lines = [HEADER.format(crate=crate.name)]
    if config.get("limits"):
        lines.append("[limits]")
        for k, v in config["limits"].items():
            lines.append(f"{k} = {v}")
        lines.append("")
    lines.append("exempt = [")
    for pat in config.get("exempt", []):
        lines.append(f"    {quote(pat)},")
    lines.append("]")
    lines.append("")
    for e in sorted(exceptions, key=lambda e: (e["path"], e["what"])):
        lines.append("[[exception]]")
        lines.append(f"path = {quote(e['path'])}")
        lines.append(f"what = {quote(e['what'])}")
        lines.append(f"size = {e['size']}")
        lines.append(f"reason = {quote(e.get('reason', 'today'))}")
        lines.append("")
    SIZES.mkdir(parents=True, exist_ok=True)
    (SIZES / f"{crate.name}.toml").write_text("\n".join(lines), encoding="utf-8", newline="\n")


def main() -> int:
    mode = sys.argv[1] if len(sys.argv) > 1 else "--check"
    failures = []
    for crate in rustscan.crates(ROOT):
        config = load(crate)
        limits = {**DEFAULTS, **config.get("limits", {})}
        found = measure(crate, limits, config.get("exempt", []))
        known = {(e["path"], e["what"]): e for e in config.get("exception", [])}
        if mode == "--record":
            entries = [
                {"path": p, "what": w, "size": s, "reason": known.get((p, w), {}).get("reason", "today")}
                for (p, w), (s, _) in found.items()
            ]
            write(crate, config, entries)
            continue
        kept = []
        for key, entry in known.items():
            if key not in found:
                if mode == "--prune":
                    continue
                failures.append(f"{crate.name}: stale exception {key[0]} {key[1]}: remove it (--prune)")
                kept.append(entry)
                continue
            size = found[key][0]
            if size > entry["size"]:
                failures.append(
                    f"{key[0]}: {key[1]} is {size} lines, its exception allows {entry['size']}"
                )
            if mode == "--prune" and size < entry["size"]:
                entry = {**entry, "size": size}
            kept.append(entry)
        for key, (size, limit) in sorted(found.items()):
            if key not in known:
                failures.append(f"{key[0]}: {key[1]} is {size} lines, the limit is {limit}")
        if mode == "--prune":
            write(crate, config, kept)
    for f in failures:
        print(f)
    if failures:
        print(f"check-sizes: {len(failures)} problem(s)")
        return 1
    print("check-sizes: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
