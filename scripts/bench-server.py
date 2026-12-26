#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Runs the server's bench without a network and fails when it got slower than the kept figures.

    python scripts/bench-server.py           run it three times and compare the best of each
    python scripts/bench-server.py --write   keep what it measured as the new figures

The bench is `app::tests::lanes_load` of romevi-server: what answering a sync costs in crowds of
several sizes, and how many syncs a second several lanes answer together. The figures are kept in
`docs/design/bench/server-cores.json` with the machine they are from, and mean something only on
that machine with nothing else running: before a release, never in CI. More than 15 % worse fails.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KEPT = ROOT / "docs" / "design" / "bench" / "server-cores.json"
BENCH = "app::tests::lanes_load"
RUNS = 3
WORSE = 0.15


def built() -> str:
    """The test program with the bench in it."""
    command = ["cargo", "test", "--release", "--locked", "-p", "romevi-server", "--lib"]
    command += ["--no-run", "--message-format", "json"]
    out = subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout
    for line in out.decode("utf-8").splitlines():
        message = json.loads(line)
        if message.get("executable") and message["target"]["name"] == "romevi_server":
            return message["executable"]
    raise SystemExit("cargo built no test program")


def measured(program: str) -> dict[str, dict]:
    """One run: each line of the bench by its name and sizes."""
    command = [program, BENCH, "--ignored", "--nocapture", "--test-threads", "1"]
    out = subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout
    lines = {}
    for line in out.decode("utf-8").splitlines():
        if "BENCH {" in line:
            found = json.loads(line[line.index("BENCH ") + len("BENCH ") :])
            name = "{name}, {players} players, crowds of {crowd}, lanes {lanes}".format(**found)
            lines[name] = found
    return lines


def best(runs: list[dict[str, dict]]) -> dict[str, dict]:
    """Of each line the run that answered most: the others were disturbed more."""
    return {
        name: max((run[name] for run in runs), key=lambda line: line["syncs_a_second"])
        for name in runs[0]
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--write", action="store_true", help="keep these as the new figures")
    parser.add_argument("--program", help="a test program built already")
    options = parser.parse_args()
    program = options.program or built()
    now = best([measured(program) for _ in range(RUNS)])
    if options.write:
        machine = f"{platform.processor()}, {os.cpu_count()} processors, {platform.system()}"
        KEPT.parent.mkdir(parents=True, exist_ok=True)
        text = json.dumps({"machine": machine, "lines": now}, indent=2) + "\n"
        KEPT.write_text(text, encoding="utf-8", newline="\n")
        print(f"kept in {KEPT.relative_to(ROOT)}")
        return
    kept = json.loads(KEPT.read_text(encoding="utf-8"))
    print(f"kept figures are from: {kept['machine']}")
    failed = 0
    for name, line in now.items():
        before = kept["lines"].get(name)
        if before is None:
            print(f"  new   {name}: {line['syncs_a_second']} syncs a second")
            continue
        change = line["syncs_a_second"] / before["syncs_a_second"] - 1
        slower = change < -WORSE
        failed += slower
        verdict = "WORSE" if slower else "ok   "
        figures = f"{before['syncs_a_second']} -> {line['syncs_a_second']} syncs a second"
        print(f"  {verdict} {name}: {figures} ({change:+.0%}), {line['under_lock_us']} us locked")
    if failed:
        sys.exit(f"{failed} line(s) more than {WORSE:.0%} slower than kept")


if __name__ == "__main__":
    main()
