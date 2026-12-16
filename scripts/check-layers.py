#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Checks the layer rules of docs/design/ARCHITECTURE.md: which crate and which module may use
which.

    python scripts/check-layers.py            check every crate; exits 1 on a violation
    python scripts/check-layers.py --prune    also drop `[known]` entries that no longer occur
    python scripts/check-layers.py --record   write today's violations into `[known]` (S0 only)

Each crate with a file `scripts/layers/<crate>.toml` is checked:

- `[crate] uses`: the workspace crates its Cargo.toml may name (dependencies and
  build-dependencies; dev-dependencies are free).
- `[modules]`: for each unit (a module path under `src/`, written `a` or `a/b`), the units it may
  reference. A file belongs to the longest unit that is a prefix of its module path; a reference
  `crate::a::b::..` (or `super::..`, resolved) goes to the longest unit that is a prefix of the
  path it names (`crate::Item` of lib.rs goes where `[plan] lib` says). An entry `x` allows `x` and every unit under it; `x!` allows `x` alone. A unit
  may always use itself and the units under it. Code under `#[cfg(test)]` and test files are not
  checked.
- `[plan]`: where today's top-level modules go in the target layout (`entities =
  "world/entities"`). A module is checked as if it were already there. Every entry is a module
  not yet moved; the table ends empty.
- `[[forbidden]]`: `paths` (globs over the crate's files), `except` (globs), `words` (texts that
  must not appear in their code, comments and strings not counted).
- `[[stems]]`: for each file matching `each` (a glob with one `*`), every pattern in `needs`
  (`{}` is the `*` part) must exist; `except` lists stems that are exempt.
- `[known]`: violations that exist today, as `edges` ("from -> to"), `forbidden`
  ("path: word"), `crates` (dependency names) and `stems` (missing paths). A violation not listed
  fails; an entry that no longer occurs fails too (`--prune` removes it). The lists may only
  get shorter.
"""

from __future__ import annotations

import fnmatch
import re
import sys
import tomllib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rustscan  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
LAYERS = ROOT / "scripts" / "layers"

CRATE_PATH = re.compile(r"(?<![A-Za-z0-9_$])crate::((?:[A-Za-z_][A-Za-z0-9_]*::)*[A-Za-z_][A-Za-z0-9_]*|\{)")
SUPER_PATH = re.compile(r"(?<![A-Za-z0-9_:])((?:super::)+)((?:[A-Za-z_][A-Za-z0-9_]*::)*[A-Za-z_][A-Za-z0-9_]*|\{)?")
INLINE_MOD = re.compile(r"\bmod\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{")


def module_path(local: Path) -> list[str]:
    """`src/a/b.rs` -> [a, b]; `src/a/mod.rs` -> [a]; `src/lib.rs` -> []."""
    parts = list(local.parts[1:])  # drop "src"
    last = parts.pop()
    if parts and parts[0] == "bin":
        return ["bin"]
    if last in ("lib.rs", "main.rs") and not parts:
        return []
    if last != "mod.rs":
        parts.append(last[:-3])
    return parts


def group_items(masked: str, brace: int) -> list[str]:
    """The first identifiers of each item of a `{a, b::c, d::{e}}` group at `brace`."""
    end = rustscan.match_brace(masked, brace)
    inner = masked[brace + 1 : end]
    items, depth, cur = [], 0, ""
    for ch in inner:
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
        if ch == "," and depth == 0:
            items.append(cur)
            cur = ""
        else:
            cur += ch
    items.append(cur)
    out = []
    for item in items:
        m = re.match(r"\s*([A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)*)", item)
        if m and m.group(1) not in ("self",):
            out.append(m.group(1))
    return out


class Crate:
    def __init__(self, path: Path, config: dict):
        self.path = path
        self.config = config
        self.modules = {k: v for k, v in config.get("modules", {}).items()}
        self.plan = config.get("plan", {})
        self.top = self.top_modules()

    def top_modules(self) -> set[str]:
        src = self.path / "src"
        names = {p.stem for p in src.glob("*.rs") if not rustscan.is_test_file(Path("src", p.name))} | {p.name for p in src.iterdir() if p.is_dir()}
        return names - {"lib", "main", "bin"}

    def planned(self, path: list[str]) -> list[str]:
        if path and path[0] in self.plan:
            return self.plan[path[0]].split("/") + path[1:]
        return path

    def unit(self, path: list[str]) -> str:
        """The unit of a (planned) module path: the longest key of `[modules]` it starts with."""
        best = ""
        for key in self.modules:
            parts = key.split("/")
            if path[: len(parts)] == parts and len(key) > len(best):
                best = key
        if best:
            return best
        return "/".join(path[:1]) or "<root>"

    def target(self, path: list[str]) -> str:
        """The unit a referenced path (from the crate root) lands in."""
        if not path:
            return self.unit(self.planned([]))
        if path[0] in self.top:
            return self.unit(self.planned(path))
        # An item of lib.rs: `[plan] lib` says where those go.
        return self.unit(self.planned(["lib"]))

    def allowed(self, source: str, target: str) -> bool:
        if source == target or target.startswith(source + "/"):
            return True
        for entry in self.modules.get(source, []):
            if entry.endswith("!"):
                if target == entry[:-1]:
                    return True
            elif target == entry or target.startswith(entry + "/"):
                return True
        return False

    def edges(self) -> set[str]:
        found = set()
        if not self.modules:
            return found
        for path in rustscan.rust_files(self.path):
            local = path.relative_to(self.path)
            if rustscan.is_test_file(local):
                continue
            mod = module_path(local)
            if not mod or mod == ["bin"] and "bin" not in self.modules:
                continue
            masked = rustscan.without_tests(rustscan.mask(rustscan.read(path)))
            source = self.unit(self.planned(mod))
            if source not in self.modules:
                continue
            inline = [(m.group(1), m.end() - 1, rustscan.match_brace(masked, m.end() - 1)) for m in INLINE_MOD.finditer(masked)]
            for target_path in self.references(masked, mod, inline):
                target = self.target(target_path)
                if not self.allowed(source, target):
                    found.add(f"{source} -> {target}")
        return found

    def references(self, masked: str, mod: list[str], inline) -> list[list[str]]:
        refs = []
        for m in CRATE_PATH.finditer(masked):
            if m.group(1) == "{":
                for item in group_items(masked, m.end() - 1):
                    refs.append(item.split("::"))
            else:
                refs.append(m.group(1).split("::"))
        for m in SUPER_PATH.finditer(masked):
            ups = m.group(1).count("super::")
            here = mod + [name for name, a, b in inline if a < m.start() < b]
            base = here[: max(len(here) - ups, 0)] if len(here) - ups >= 0 else []
            rest = m.group(2)
            if rest == "{":
                for item in group_items(masked, m.end() - 1):
                    refs.append(base + item.split("::"))
            elif rest:
                refs.append(base + rest.split("::"))
        return refs

    def crate_names(self) -> set[str]:
        text = (self.path / "Cargo.toml").read_text(encoding="utf-8")
        data = tomllib.loads(text)
        names = set()
        for table in ("dependencies", "build-dependencies"):
            for name in data.get(table, {}):
                names.add(name)
        for target in data.get("target", {}).values():
            for table in ("dependencies", "build-dependencies"):
                names.update(target.get(table, {}))
        workspace = {p.name for p in rustscan.crates(ROOT)}
        return {n for n in names if n in workspace}

    def crates(self) -> set[str]:
        if "crate" not in self.config:
            return set()
        uses = set(self.config["crate"].get("uses", []))
        return {n for n in self.crate_names() if n not in uses}

    def forbidden(self) -> set[str]:
        found = set()
        for rule in self.config.get("forbidden", []):
            for path in sorted(self.path.rglob("*.rs")):
                rel = path.relative_to(self.path).as_posix()
                if "target/" in rel or rustscan.is_test_file(path.relative_to(self.path)):
                    continue
                if not any(fnmatch.fnmatch(rel, p) for p in rule["paths"]):
                    continue
                if any(fnmatch.fnmatch(rel, p) for p in rule.get("except", [])):
                    continue
                code = rustscan.without_tests(rustscan.mask(rustscan.read(path)))
                for word in rule["words"]:
                    if re.search(r"(?<![A-Za-z0-9_])" + re.escape(word) + r"(?![A-Za-z0-9_])", code):
                        found.add(f"{rel}: {word}")
        return found

    def stems(self) -> set[str]:
        found = set()
        for rule in self.config.get("stems", []):
            pattern = rule["each"]
            prefix, _, suffix = pattern.partition("*")
            for path in sorted(ROOT.glob(pattern)):
                rel = path.relative_to(ROOT).as_posix()
                stem = rel[len(prefix) : len(rel) - len(suffix)]
                if stem in rule.get("except", []):
                    continue
                for need in rule["needs"]:
                    want = need.replace("{}", stem)
                    if not (ROOT / want).exists():
                        found.add(want)
        return found


def quote(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def write_known(path: Path, known: dict[str, list[str]]) -> None:
    text = path.read_text(encoding="utf-8")
    head = text.split("\n[known]", 1)[0].rstrip("\n")
    lines = [head, "", "[known]"]
    for key in ("crates", "edges", "forbidden", "stems"):
        lines.append(f"{key} = [")
        for item in sorted(known.get(key, [])):
            lines.append(f"    {quote(item)},")
        lines.append("]")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def main() -> int:
    mode = sys.argv[1] if len(sys.argv) > 1 else "--check"
    failures = []
    for file in sorted(LAYERS.glob("*.toml")):
        crate_dir = ROOT / "crates" / file.stem
        config = tomllib.loads(file.read_text(encoding="utf-8"))
        crate = Crate(crate_dir, config)
        for name in crate.plan:
            if name != "lib" and name not in crate.top:
                failures.append(f"{file.stem}: [plan] names `{name}`, which is no module any more: remove it")
        if crate.modules:
            for name in sorted(crate.top):
                if crate.unit(crate.planned([name])) not in crate.modules:
                    failures.append(f"{file.stem}: module `{name}` belongs to no unit: add it to [modules] or [plan]")
        now = {
            "crates": crate.crates(),
            "edges": crate.edges(),
            "forbidden": crate.forbidden(),
            "stems": crate.stems(),
        }
        known = {k: set(v) for k, v in config.get("known", {}).items()}
        if mode == "--record":
            write_known(file, {k: sorted(v) for k, v in now.items()})
            continue
        for key, items in now.items():
            for item in sorted(items - known.get(key, set())):
                failures.append(f"{file.stem}: {key}: {item}")
        stale = {k: known.get(k, set()) - now[k] for k in now}
        if mode == "--prune":
            write_known(file, {k: sorted(known.get(k, set()) & now[k]) for k in now})
        else:
            for key, items in stale.items():
                for item in sorted(items):
                    failures.append(f"{file.stem}: [known] {key} `{item}` no longer occurs: remove it (--prune)")
    for f in failures:
        print(f)
    if failures:
        print(f"check-layers: {len(failures)} problem(s)")
        return 1
    print("check-layers: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
