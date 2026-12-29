#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""ROME VI as a mod for Vice Mods VI: the package that brings all of it and holds no updater.

    python scripts/vice-mods-package.py lay <version> <stage> --launcher <romevi.exe>
                                        --built <release folder> --nui <folder>
                                        --licenses <folder> --commit <commit>
        Lays the version's folder in the stage and prints `packed=<version> <SHA-256 of its list>`,
        what romevi.dll is then built with as ROMEVI_PACKED (without its feature `updater`).
    python scripts/vice-mods-package.py pack <version> <stage> <romevi.dll> <out> --id <owner/slug>
                                        [--notes FILE]
        Checks that romevi.dll loads that version and that neither it nor the launcher holds an
        updater, and writes romevi.vmod into <out>.

What a player gets, through Vice Mods or by hand (docs/design/ROMEVI-MOD.md): the content of
`native/`, that is romevi.dll and, beside it, romevi/<version>. Standard library only.
"""

import argparse
import hashlib
import importlib.util
import json
import re
import shutil
import sys
from pathlib import Path

spec = importlib.util.spec_from_file_location("mod_package", Path(__file__).with_name("mod-package.py"))
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
Refused = mod.Refused

PACKAGE = "romevi.vmod"
# The folder of the package that is installed, and the version's folder in it.
NATIVE = "native"
BESIDE = "romevi"
# The version's own copy of the first DLL, for a start into a server. The list cannot name it: the DLL
# holds the list's SHA-256.
ALONE = f"mods/{mod.FIRST_DLL}"
ICON = mod.ROOT / "deploy" / "vice-mods" / "icon.png"
MANIFEST = mod.ROOT / "deploy" / "vice-mods" / "vicemod.json"
README = mod.ROOT / "deploy" / "vice-mods" / "README.md"
# What the manifest says in the place of the package's own.
ID_PLACE = "owner/rome-vi"
VERSION_PLACE = "0.0.0"
ID = re.compile(r"^[a-z0-9][a-z0-9-]{1,22}[a-z0-9]/[a-z0-9][a-z0-9-]*[a-z0-9]$")
# Their limits for a package.
ENTRIES_MAX = 1000
SIZE_MAX = 1 << 30
PATH_MAX = 240
CHANGELOG_MAX = 20_000
# What only the code that looks for, brings or replaces ROME VI's own files holds. Each is in the
# normal build (`crates/romevi-mod` with `updater`; romevi-client `online/mod_feed.rs`,
# `selfupdate.rs`, `online/guard.rs`).
UPDATER_IN_DLL = ("api.romevi.net", "api/v1/downloads", "winhttp", "r2.cloudflarestorage.com", "CreateProcessW", "update.lock")
UPDATER_IN_LAUNCHER = ("api/v1/downloads", "romevi-mod-windows.zip", "launcher/guard/program")
# The function by which their loader knows a mod.
EXPORT = b"vm6_mod_query"


def lay(version, stage, launcher, built, nui, licenses, commit):
    """The version's folder in the stage; the version and the SHA-256 of its list."""
    if not mod.VERSION.match(version):
        raise Refused(f"a version reads X.Y.Z, not {version!r}")
    files = mod.version_files(launcher, built, nui, licenses, commit, version)
    # One folder for all licenses: on Windows the two spellings are one folder anyway.
    files = {re.sub(r"^licenses/", "LICENSES/", name): source for name, source in files.items()}
    mod.check_paths(files)
    sums = "".join(f"{hashlib.sha256(mod.content(files[name])).hexdigest()}  {name}\n" for name in sorted(files)).encode()
    files[mod.SUMS] = sums
    folder = stage / NATIVE / BESIDE / version
    if folder.exists():
        shutil.rmtree(folder)
    for name, source in files.items():
        to = folder / name
        to.parent.mkdir(parents=True, exist_ok=True)
        to.write_bytes(mod.content(source))
    return f"{version} {hashlib.sha256(sums).hexdigest()}"


def held(carried, words):
    """Which of the words a program holds, as Windows' two kinds of text."""
    lower = carried.lower()
    return [word for word in words if any(word.lower().encode(kind) in lower for kind in ("utf-8", "utf-16-le"))]


def check_programs(version, folder, dll):
    sums = hashlib.sha256((folder / mod.SUMS).read_bytes()).hexdigest()
    carried = dll.read_bytes()
    if f"{version} {sums}".encode() not in carried:
        raise Refused(f"{dll.name} was not built for this version (ROMEVI_PACKED)")
    if EXPORT not in carried:
        raise Refused(f"{dll.name} has no {EXPORT.decode()}: their loader would not take it")
    launcher = folder / "launcher" / "romevi.exe"
    for program, words in ((dll, UPDATER_IN_DLL), (launcher, UPDATER_IN_LAUNCHER)):
        found = held(program.read_bytes(), words)
        if found:
            raise Refused(f"{program.name} holds an updater: {', '.join(found)}")


def manifest(package_id, version):
    if not ID.match(package_id):
        raise Refused(f"an id reads owner/slug, not {package_id!r}")
    text = MANIFEST.read_text(encoding="utf-8").replace(ID_PLACE, package_id).replace(VERSION_PLACE, version)
    json.loads(text)
    return text.encode()


def pack(version, stage, dll, out, package_id, notes=""):
    folder = stage / NATIVE / BESIDE / version
    if not (folder / mod.SUMS).is_file():
        raise Refused(f"version {version} is not laid in {stage}")
    check_programs(version, folder, dll)
    files = {
        "vicemod.json": manifest(package_id, version),
        "README.md": README,
        "CHANGELOG.md": f"# {version}\n\n{notes.strip() or 'See https://docs.romevi.net.'}\n"[:CHANGELOG_MAX].encode(),
        "LICENSE": mod.ROOT / "LICENSE",
        "icon.png": ICON,
        f"{NATIVE}/{mod.FIRST_DLL}": dll,
        f"{NATIVE}/{BESIDE}/{version}/{ALONE}": dll,
    }
    for file in sorted(folder.rglob("*")):
        name = file.relative_to(folder).as_posix()
        if file.is_file() and name != ALONE:
            files[f"{NATIVE}/{BESIDE}/{version}/{name}"] = file
    mod.check_paths(files)
    if len(files) > ENTRIES_MAX or max(map(len, files)) > PATH_MAX:
        raise Refused(f"over their limits: {len(files)} files, the longest path {max(map(len, files))}")
    out.mkdir(parents=True, exist_ok=True)
    package = out / PACKAGE
    mod.write_zip(package, files)
    size = package.stat().st_size
    if size > SIZE_MAX:
        raise Refused(f"over their limit: {size} bytes")
    print(f"{PACKAGE}: ROME VI {version}, {len(files)} files, {size / 1e6:.1f} MB")
    return package


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    laying = commands.add_parser("lay")
    laying.add_argument("version")
    laying.add_argument("stage", type=Path)
    for name in ("--launcher", "--built", "--nui", "--licenses"):
        laying.add_argument(name, type=Path, required=True)
    laying.add_argument("--commit", required=True)
    packing = commands.add_parser("pack")
    packing.add_argument("version")
    packing.add_argument("stage", type=Path)
    packing.add_argument("dll", type=Path)
    packing.add_argument("out", type=Path)
    packing.add_argument("--id", required=True)
    packing.add_argument("--notes", type=Path)
    given = parser.parse_args(argv)
    try:
        if given.command == "lay":
            packed = lay(given.version, given.stage, given.launcher, given.built, given.nui, given.licenses, given.commit)
            print(f"packed={packed}")
        else:
            notes = given.notes.read_text(encoding="utf-8") if given.notes else ""
            pack(given.version, given.stage, given.dll, given.out, given.id, notes)
    except (Refused, OSError) as error:
        sys.exit(f"vice-mods-package: {error}")


if __name__ == "__main__":
    main(sys.argv[1:])
