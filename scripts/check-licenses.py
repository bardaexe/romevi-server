#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks that every tracked source file is under the GNU General Public License, version 3 or
later, as the root LICENSE says, and that nothing still names a ROME VI license of its own.

    python scripts/check-licenses.py           check; exits 1 when a file is wrong
    python scripts/check-licenses.py --fix     add the missing SPDX lines (a line that is there
                                               is never changed: fix a wrong one by hand)
    python scripts/check-licenses.py --list    print each checked file with its license

The map is scripts/license-map.toml: the first `[[paths]]` rule whose pattern matches a file
gives its license (third-party files under their own licenses), otherwise `default`
(GPL-3.0-or-later). A file passes when:

- its first lines hold `SPDX-License-Identifier: <the license of its path>` (files whose
  extension is in `headers`; others are covered by the root LICENSE alone);
- no file's header, and no `Cargo.toml` or `package.json` license field, names a ROME VI
  license (`LicenseRef-ROMEVI-...`): everything of ROME VI's own is GPL-3.0-or-later. The
  `licensing/relicense-gpl.py` script of the workspace moves old files over.
"""

from __future__ import annotations

import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MAP = Path(__file__).resolve().parent / "license-map.toml"
HEAD_LINES = 15
# Bytes read to tell a binary file from a text file.
BINARY_PROBE = 8192

# Comment syntax per extension: (line prefix, line suffix).
COMMENTS = {
    "rs": ("//", ""), "ts": ("//", ""), "tsx": ("//", ""), "js": ("//", ""), "jsx": ("//", ""),
    "mjs": ("//", ""), "cjs": ("//", ""), "h": ("//", ""), "c": ("//", ""), "cpp": ("//", ""),
    "hpp": ("//", ""), "hlsl": ("//", ""), "hlsli": ("//", ""), "wgsl": ("//", ""),
    "css": ("/*", " */"), "scss": ("//", ""), "html": ("<!--", " -->"),
    "lua": ("--", ""), "sql": ("--", ""), "py": ("#", ""), "ps1": ("#", ""), "psm1": ("#", ""),
    "sh": ("#", ""), "toml": ("#", ""), "yml": ("#", ""), "yaml": ("#", ""),
}

SPDX = re.compile(r"SPDX-License-Identifier:\s*([^\s*>-][^\r\n]*?)\s*(?:\*/|-->)?\s*$", re.M)
# The source-available and private licenses ROME VI used before it moved everything to the GPL.
RETIRED = re.compile(r"LicenseRef-ROMEVI\b[-A-Za-z0-9.]*")
MANIFEST_LICENSE = {
    "Cargo.toml": re.compile(r'^[ \t]*license[ \t]*=[ \t]*"([^"]*)"', re.M),
    "package.json": re.compile(r'^  "license"[ \t]*:[ \t]*"([^"]*)"', re.M),
}


def glob_regex(pattern: str) -> re.Pattern[str]:
    """A path pattern: `**` any number of folders, `*` within one name, `?` one character."""
    out, i = "", 0
    while i < len(pattern):
        if pattern.startswith("**/", i):
            out, i = out + "(?:.*/)?", i + 3
        elif pattern.startswith("**", i):
            out, i = out + ".*", i + 2
        elif pattern[i] == "*":
            out, i = out + "[^/]*", i + 1
        elif pattern[i] == "?":
            out, i = out + "[^/]", i + 1
        else:
            out, i = out + re.escape(pattern[i]), i + 1
    if pattern.endswith("/"):
        out += ".*"
    return re.compile(out + r"\Z")


class Map:
    def __init__(self, path: Path) -> None:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        self.default: str = data["default"]
        self.copyright: str = data.get("copyright", "")
        self.headers: set[str] = set(data.get("headers", []))
        self.skip = [glob_regex(p) for p in data.get("skip", [])]
        self.rules = [
            (rule["license"], [glob_regex(p) for p in rule["match"]], rule.get("copyright"))
            for rule in data.get("paths", [])
        ]

    def rule(self, path: str) -> tuple[str, str]:
        for license, patterns, copyright in self.rules:
            if any(p.match(path) for p in patterns):
                return license, copyright if copyright is not None else self.copyright
        return self.default, self.copyright

    def skipped(self, path: str) -> bool:
        return any(p.match(path) for p in self.skip)


def tracked() -> list[str]:
    out = subprocess.run(
        ["git", "ls-files", "-z"], cwd=ROOT, check=True, capture_output=True
    ).stdout
    return sorted(p for p in out.decode("utf-8").split("\0") if p)


def extension(path: str) -> str:
    name = path.rsplit("/", 1)[-1]
    return name.rsplit(".", 1)[-1].lower() if "." in name else ""


def read_text(file: Path) -> str | None:
    """The file's text, or None for a binary or non-UTF-8 file."""
    data = file.read_bytes()
    if b"\0" in data[:BINARY_PROBE]:
        return None
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return None


def header_insert(text: str, ext: str, lines: list[str]) -> str:
    """`text` with `lines` (already commented) at its top, after a shebang, an encoding line or a
    doctype, in the file's own line endings."""
    newline = "\r\n" if "\r\n" in text else "\n"
    bom = "\ufeff" if text.startswith("\ufeff") else ""
    body = text[len(bom):]
    keep = ""
    first = body.split("\n", 1)[0]
    if (first.startswith("#!") and not first.startswith("#![")) or (ext == "html" and first.lower().startswith("<!doctype")):
        keep, body = first + "\n", body.split("\n", 1)[1] if "\n" in body else ""
        if ext == "py":
            second = body.split("\n", 1)[0]
            if re.match(r"#.*coding[:=]", second):
                keep, body = keep + second + "\n", body.split("\n", 1)[1]
    elif ext == "py" and re.match(r"#.*coding[:=]", first):
        keep, body = first + "\n", body.split("\n", 1)[1] if "\n" in body else ""
    block = newline.join(lines) + newline
    # A blank line after the header unless the file opens with its own comment block.
    if body and not body.startswith(("\r\n", "\n")):
        block += newline
    return bom + keep + block + body


def main(argv: list[str]) -> int:
    fix, show = "--fix" in argv, "--list" in argv
    licenses = Map(MAP)
    problems: list[str] = []
    fixed = 0
    for path in tracked():
        file = ROOT / path
        if not file.is_file() or licenses.skipped(path):
            continue
        text = read_text(file)
        if text is None:
            continue
        head = "\n".join(text.splitlines()[:HEAD_LINES])
        found = SPDX.search(head)
        if found is not None and RETIRED.search(found.group(1)):
            problems.append(
                f"{path}: SPDX-License-Identifier is {found.group(1).strip()}, a license ROME VI "
                "no longer uses: everything of its own is GPL-3.0-or-later"
            )
            continue
        manifest = MANIFEST_LICENSE.get(path.rsplit("/", 1)[-1])
        if manifest is not None:
            field = manifest.search(text)
            if field is not None and RETIRED.search(field.group(1)):
                problems.append(
                    f"{path}: license is {field.group(1)}, a license ROME VI no longer uses "
                    "(GPL-3.0-or-later)"
                )
        ext = extension(path)
        if ext not in licenses.headers:
            continue
        license, copyright = licenses.rule(path)
        if show:
            print(f"{license:24} {path}")
        if found is None:
            if fix:
                prefix, suffix = COMMENTS[ext]
                lines = [f"{prefix} {copyright}{suffix}"] if copyright else []
                lines.append(f"{prefix} SPDX-License-Identifier: {license}{suffix}")
                text = header_insert(text, ext, lines)
                file.write_bytes(text.encode("utf-8"))
                fixed += 1
            else:
                problems.append(f"{path}: no SPDX-License-Identifier line (expected {license})")
        elif found.group(1).strip() != license:
            problems.append(
                f"{path}: SPDX-License-Identifier is {found.group(1).strip()}, "
                f"the map says {license}"
            )
    for problem in problems:
        print(problem, file=sys.stderr)
    if fix:
        print(f"added {fixed} SPDX header(s)")
    if problems:
        print(f"{len(problems)} problem(s); the map is scripts/license-map.toml", file=sys.stderr)
        return 1
    if not fix:
        print("every file names the license of its path")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
