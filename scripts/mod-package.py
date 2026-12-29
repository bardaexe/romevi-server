#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""ROME VI as a mod: what its release is made of (product `mod`, .github/workflows/mod.yml).

    python scripts/mod-package.py inputs
        The hash of what romevi.dll, the first DLL, is built from. While it stays the same, the
        published romevi.dll is used again and none is built.
    python scripts/mod-package.py fetch <folder>
        Into the folder: launcher/romevi.exe, the newest published launcher, and earlier/, the
        newest published package's mods/ (empty while there is none). Prints `dll=reuse` when
        earlier/romevi.dll is of these inputs, else `dll=build`.
    python scripts/mod-package.py pack <version> <folder> <out> --built <release folder> --nui <folder>
                                       --licenses <folder> --commit <commit>
        Checks everything and writes romevi-mod-windows.zip, and romevi-dll.zip for sites that take
        no loose DLL, into <out>; and into <out>/github romevi.dll with its SHA-256 and the commit
        it was built from, for a release of the DLL alone.

The package holds one version's folder of ROME VI's home (docs/design/ROMEVI-MOD.md; romevi-client
docs/ROMEVI-MOD.md). SHA256SUMS at its root names every other file; the portal signs its list when
the package is registered. Standard library only, but for `git` and `cargo tree` in `inputs`.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import urllib.error
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
API = os.environ.get("PORTAL_API_ORIGIN", "https://api.romevi.net").strip().rstrip("/")

PACKAGE = "romevi-mod-windows.zip"
# The first DLL alone, for sites that take only archives.
FIRST_DLL_PACKAGE = "romevi-dll.zip"
SUMS = "SHA256SUMS"
FIRST_DLL = "romevi.dll"
# The licenses of the libraries in the first DLL, as the workflow lists them.
FIRST_DLL_LICENSES = "THIRD-PARTY-LICENSES-romevi-mod.txt"
KNOWN = "known.sha256"
# Beside the first DLL in the package: the hash of what it was built from, and the commit.
BUILT_FROM = "built-from.txt"
# What the first DLL is built from, besides its libraries.
SOURCES = ("crates/romevi-mod", "crates/romevi-abi", "rust-toolchain.toml")
# The first DLLs given out in any other way than a published package.
OTHER_KNOWN = ROOT / "crates" / "romevi-mod" / KNOWN
KEYS_IN = ROOT / "crates" / "romevi-mod" / "src" / "manifest.rs"
LEAST_IN = ROOT / "crates" / "romevi-client" / "src" / "selfhost" / "companion" / "older.rs"
# Only a DLL built to try a package on one PC says this.
TEST_DLL = b"ROMEVI_MOD_FEED"
# A zip entry's date: the same content gives the same file.
ENTRY_DATE = (2026, 1, 1, 0, 0, 0)
VERSION = re.compile(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$")
SHA256 = re.compile(r"^[0-9a-f]{64}$")
CHUNK = 1 << 20

README = """ROME VI: the first file

romevi.dll belongs in the mods folder of your game runtime (for VODKA: the folder "mods" beside
vodka.exe). Close the game, copy it there, start the game as always.

It is the only file you install by hand. At the first start it downloads the rest of ROME VI from
https://api.romevi.net, checks its signature and puts it in %LOCALAPPDATA%\\ROME VI\\mod. A small
sign shows how far it is; you can play meanwhile. When it is done, restart the game once. From then
on, press Home in the game to open ROME VI.

To remove it: close the game, delete romevi.dll and the folder above.

Help:          https://docs.romevi.net/players/other-launchers
Source code:   https://github.com/bardaexe/romevi-server (crates/romevi-mod), GPL-3.0-or-later,
               the licence is in LICENSE.txt and ADDITIONAL-TERMS.md. The libraries in it and
               their licences: licenses\\THIRD-PARTY-LICENSES-romevi-mod.txt
"""


class Refused(Exception):
    pass


def digest(path):
    found = hashlib.sha256()
    with Path(path).open("rb") as file:
        for chunk in iter(lambda: file.read(CHUNK), b""):
            found.update(chunk)
    return found.hexdigest()


def release_keys(source):
    """The public release keys built into the first DLL (`RELEASE_KEYS`)."""
    found = re.search(r"const RELEASE_KEYS: &\[&str\] = &\[(.*?)\];", source, re.DOTALL)
    return re.findall(r'"([A-Za-z0-9_-]{43})"', found.group(1)) if found else []


def least_launcher(source):
    """The oldest launcher the game works with (`LEAST`)."""
    found = re.search(r"const LEAST: Version = Version\(\[(\d+), (\d+), (\d+), \d+\]\);", source)
    if not found:
        raise Refused(f"no LEAST in {LEAST_IN.name}")
    return tuple(int(part) for part in found.groups())


def built_from_of(folder):
    """The two lines of a package's BUILT_FROM; none when the folder has none."""
    path = folder / BUILT_FROM
    lines = path.read_text(encoding="utf-8").split() if path.is_file() else []
    return tuple(lines) if len(lines) == 2 else None


def known_hashes(text):
    lines = [line.strip().lower() for line in text.splitlines() if line.strip() and not line.startswith("#")]
    wrong = [line for line in lines if not SHA256.match(line)]
    if wrong:
        raise Refused(f"not a SHA-256 in {KNOWN}: {wrong[0]!r}")
    return lines


# --- What the first DLL is built from ---


def inputs():
    found = hashlib.sha256()
    listed = subprocess.run(["git", "ls-files", "-z", "--", *SOURCES], cwd=ROOT, check=True, capture_output=True)
    for name in sorted(name for name in listed.stdout.decode().split("\0") if name):
        # As git keeps it: a checkout with other line endings is the same source.
        text = (ROOT / name).read_bytes().replace(b"\r\n", b"\n")
        found.update(name.encode() + b"\0" + hashlib.sha256(text).digest())
    tree = ["cargo", "tree", "--locked", "-p", "romevi-mod", "--edges", "normal,build", "--prefix", "none"]
    tree += ["--target", "x86_64-pc-windows-msvc", "--format", "{p} {f}"]
    libraries = subprocess.run(tree, cwd=ROOT, check=True, capture_output=True, text=True, encoding="utf-8").stdout
    # A crate of ours is listed with the folder it lies in here.
    lines = {re.sub(r" \([^)]*[/\\][^)]*\)", "", line).replace(" (*)", "").strip() for line in libraries.splitlines()}
    profile = re.findall(r"(?ms)^\[profile\.release.*?(?=^\[|\Z)", (ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    found.update("\n".join(sorted(lines) + profile).replace("\r\n", "\n").encode())
    return found.hexdigest()


# --- The published launcher and the package before ---


def ask(path):
    request = urllib.request.Request(f"{API}/api/v1{path}", headers={"User-Agent": "romevi-release"})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return json.load(answer)


def download(release, to):
    """The file of a release the portal lists, checked against the size and SHA-256 it gives."""
    link = ask(f"/downloads/{release['id']}")["url"]
    link = link if link.startswith("https://") else API + link
    to.parent.mkdir(parents=True, exist_ok=True)
    with urllib.request.urlopen(link, timeout=600) as answer, to.open("wb") as file:
        shutil.copyfileobj(answer, file)
    if to.stat().st_size != release["size"] or digest(to) != release["sha256"]:
        raise Refused(f"{release['product']} {release['version']}: the download is not what the portal lists")


def newest(listed, product):
    """The newest release of a product for Windows on the Release channel."""
    return next((r for r in listed if (r["product"], r["channel"], r["platform"]) == (product, "release", "windows")), None)


def fetch(folder):
    listed = ask("/downloads")
    launcher = newest(listed, "launcher")
    if not launcher:
        raise Refused("the portal lists no launcher for Windows")
    least = least_launcher(LEAST_IN.read_text(encoding="utf-8"))
    if tuple(int(part) for part in launcher["version"].split(".")) < least:
        wanted = ".".join(str(part) for part in least)
        raise Refused(f"the newest published launcher is {launcher['version']}, and the game works with none before {wanted}: publish the launcher first")
    download(launcher, folder / "launcher" / "romevi.exe")
    earlier = folder / "earlier"
    earlier.mkdir(parents=True, exist_ok=True)
    before = newest(listed, "mod")
    if before:
        package = folder / PACKAGE
        download(before, package)
        with zipfile.ZipFile(package) as archive:
            for name in (FIRST_DLL, KNOWN, BUILT_FROM):
                (earlier / name).write_bytes(archive.read(f"mods/{name}"))
    from_before = built_from_of(earlier)
    same = from_before and from_before[0] == inputs()
    print(f"launcher={launcher['version']}")
    print(f"earlier={before['version'] if before else ''}")
    print(f"dll={'reuse' if same else 'build'}")


# --- The package ---


def version_files(launcher, built, nui, licenses, commit, version):
    """A version's files but the first DLL, by their path in it: a file to copy, or bytes."""
    files = {
        "framework/romevi-client.dll": built / "romevi_client.dll",
        "framework/romevi-lua.dll": built / "romevi_script_plugin.dll",
        "framework/nui/romevi-nui.exe": built / "romevi-nui.exe",
        "framework/nui/romevi-nui-start.exe": built / "romevi-nui-start.exe",
        "launcher/romevi.exe": launcher,
    }
    for file in sorted(nui.rglob("*")):
        if file.is_file():
            files[f"framework/nui/{file.relative_to(nui).as_posix()}"] = file
    for name in ("LICENSE", "NOTICE.md", "ADDITIONAL-TERMS.md"):
        files[name] = ROOT / name
    for file in sorted((ROOT / "LICENSES").iterdir()):
        files[f"LICENSES/{file.name}"] = file
    for file in sorted(licenses.glob("THIRD-PARTY-LICENSES*.txt")):
        files[f"licenses/{file.name}"] = file
    files["SOURCE.txt"] = (
        f"ROME VI as a mod {version}: complete source\n\n"
        "The parts under the GNU General Public License (LICENSE names their paths) were built from\n"
        f"  https://github.com/bardaexe/romevi-server commit {commit}\n"
        "The portal's Licenses page, https://portal.romevi.net/licenses, says where else to get it,\n"
        "at no charge.\n"
    ).encode()
    return files


def layout(folder, built, nui, licenses, commit, version, built_from):
    """The package's files, by their path in it: a file to copy, or bytes."""
    files = version_files(folder / "launcher" / "romevi.exe", built, nui, licenses, commit, version)
    before = built_from_of(folder / "earlier")
    reuse = before is not None and before[0] == built_from
    dll = folder / "earlier" / FIRST_DLL if reuse else built / FIRST_DLL
    files[f"mods/{FIRST_DLL}"] = dll
    # Every first DLL ever given out: the list only grows.
    known = []
    for list_of_them in (folder / "earlier" / KNOWN, OTHER_KNOWN):
        if list_of_them.is_file():
            known += known_hashes(list_of_them.read_text(encoding="utf-8"))
    known.append(digest(dll))
    files[f"mods/{KNOWN}"] = "".join(f"{line}\n" for line in dict.fromkeys(known)).encode()
    files[f"mods/{BUILT_FROM}"] = "".join(f"{line}\n" for line in (before if reuse else (built_from, commit))).encode()
    return files


def content(source):
    return source if isinstance(source, bytes) else Path(source).read_bytes()


def check(files, keys):
    """Refuses a package that players' PCs would refuse, or that none could ever take."""
    if f"licenses/{FIRST_DLL_LICENSES}" not in files:
        raise Refused(f"licenses/{FIRST_DLL_LICENSES} is not there")
    check_paths(files)
    if not keys:
        raise Refused(f"no release key in {KEYS_IN.relative_to(ROOT).as_posix()}: the first DLL would take nothing")
    for name in (f"mods/{FIRST_DLL}", "launcher/romevi.exe"):
        carried = content(files[name])
        for key in keys:
            if key.encode() not in carried:
                raise Refused(f"{name} does not carry the release key {key}")
        if TEST_DLL in carried:
            raise Refused(f"{name} was built to try a package on one PC")


def check_paths(files):
    """Every file is there and has a path that Windows and a ZIP take."""
    missing = [name for name, source in files.items() if not isinstance(source, bytes) and not Path(source).is_file()]
    if missing:
        raise Refused(f"not there: {', '.join(missing)}")
    for name in files:
        parts = name.split("/")
        if "\\" in name or any(part in ("", ".", "..") for part in parts):
            raise Refused(f"not a path inside the package: {name}")
    if len({name.lower() for name in files}) != len(files):
        raise Refused("two files whose paths differ in upper and lower case only")


def write_zip(to, files):
    with zipfile.ZipFile(to, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for name in sorted(files):
            entry = zipfile.ZipInfo(name, ENTRY_DATE)
            entry.compress_type = zipfile.ZIP_DEFLATED
            entry.external_attr = 0o644 << 16
            archive.writestr(entry, content(files[name]))


def read_back(package):
    """The finished file as the portal and the launcher read it: SHA256SUMS names all of it."""
    with zipfile.ZipFile(package) as archive:
        listed = dict(reversed(line.split("  ", 1)) for line in archive.read(SUMS).decode("utf-8").splitlines())
        names = {name for name in archive.namelist() if name != SUMS}
        if set(listed) != names:
            raise Refused(f"{SUMS} and the package differ: {sorted(set(listed) ^ names)[:3]}")
        for name in names:
            if hashlib.sha256(archive.read(name)).hexdigest() != listed[name]:
                raise Refused(f"{SUMS} is wrong about {name}")
    return len(names)


def pack(version, folder, out, built, nui, licenses, commit, built_from=None, keys=None):
    if not VERSION.match(version):
        raise Refused(f"a version reads X.Y.Z, not {version!r}")
    built_from = built_from or inputs()
    keys = release_keys(KEYS_IN.read_text(encoding="utf-8")) if keys is None else keys
    files = layout(folder, built, nui, licenses, commit, version, built_from)
    check(files, keys)
    files[SUMS] = "".join(f"{hashlib.sha256(content(files[name])).hexdigest()}  {name}\n" for name in sorted(files)).encode()
    out.mkdir(parents=True, exist_ok=True)
    package = out / PACKAGE
    write_zip(package, files)
    count = read_back(package)
    write_zip(
        out / FIRST_DLL_PACKAGE,
        {
            f"mods/{FIRST_DLL}": files[f"mods/{FIRST_DLL}"],
            "README.txt": README.replace("\n", "\r\n").encode(),
            "LICENSE.txt": ROOT / "LICENSES" / "GPL-3.0-or-later.txt",
            "ADDITIONAL-TERMS.md": ROOT / "ADDITIONAL-TERMS.md",
            f"licenses/{FIRST_DLL_LICENSES}": files[f"licenses/{FIRST_DLL_LICENSES}"],
        },
    )
    first = digest(files[f"mods/{FIRST_DLL}"])
    alone = out / "github"
    alone.mkdir(exist_ok=True)
    for name in (FIRST_DLL, BUILT_FROM):
        (alone / name).write_bytes(content(files[f"mods/{name}"]))
    (alone / f"{SUMS}.txt").write_text(f"{first}  {FIRST_DLL}\n", encoding="utf-8", newline="\n")
    in_repository = known_hashes(OTHER_KNOWN.read_text(encoding="utf-8")) if OTHER_KNOWN.is_file() else []
    print(f"{PACKAGE}: ROME VI {version}, {count} files, {package.stat().st_size / 1e6:.1f} MB")
    print(f"{FIRST_DLL}: {first}{'' if first in in_repository else ' (new)'}")


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("inputs")
    commands.add_parser("fetch").add_argument("folder", type=Path)
    packing = commands.add_parser("pack")
    packing.add_argument("version")
    packing.add_argument("folder", type=Path)
    packing.add_argument("out", type=Path)
    for name in ("--built", "--nui", "--licenses"):
        packing.add_argument(name, type=Path, required=True)
    packing.add_argument("--commit", required=True)
    given = parser.parse_args(argv)
    try:
        if given.command == "inputs":
            print(inputs())
        elif given.command == "fetch":
            fetch(given.folder)
        else:
            pack(given.version, given.folder, given.out, given.built, given.nui, given.licenses, given.commit)
    except (Refused, urllib.error.URLError, KeyError, zipfile.BadZipFile) as error:
        sys.exit(f"mod-package: {error}")


if __name__ == "__main__":
    main(sys.argv[1:])
