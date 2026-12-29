#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""The GitHub release of a version that is on the portal's Release channel.

    python scripts/github-release.py <product> <version> <commit> [--dry-run]

product: mod | server | launcher | client (the game build). commit: the full one it was built from.

Everything comes from the portal: the notes, and the very files players get there, each checked
against the size and SHA-256 the portal lists. So it works for any version that is on Release, also
long after its run, and a version that is not there gets no release. Of the mod only romevi.dll goes
up, taken out of the checked package: it loads the rest itself, signed, and launchers that install
from GitHub offer every other file of a release to the player as a mod too.

Safe to run again: the tag must be on the commit, a release that is whole stays as it is, a file that
is missing (a system published later) is added, and a published file is never replaced by another one.
The release is a draft until every file is up. romevi-server holds two products, so there the mod is
the "Latest" and the server never is: /releases/latest/download/romevi.dll stays the newest mod.

Needs GITHUB_TOKEN (permission contents: write) and GITHUB_REPOSITORY, which must be the product's.
--dry-run reads and downloads, and shows what it would do; it needs no token. Standard library only.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path
from typing import NamedTuple

PORTAL = os.environ.get("PORTAL_API_ORIGIN", "https://api.romevi.net").strip().rstrip("/")
GITHUB = os.environ.get("GITHUB_API_URL", "https://api.github.com").rstrip("/")
SUMS = "SHA256SUMS.txt"
FIRST_DLL = "romevi.dll"
VERSION = re.compile(r"^\d+(\.\d+){0,2}$")
COMMIT = re.compile(r"^[0-9a-f]{40}$")
# The pauses before the second try and the ones after it, in seconds.
PAUSES = (5, 20, 60)
TOO_MANY_REQUESTS = 429
SERVER_FAILS = 500
NOT_FOUND = 404
ASK_TIMEOUT = 60
FILE_TIMEOUT = 1800
PER_PAGE = 100
CHUNK = 1 << 20


class Product(NamedTuple):
    repository: str
    tag: str
    title: str
    # Whether its newest version is the repository's "Latest".
    latest: bool
    intro: str


PRODUCTS = {
    "mod": Product(
        "bardaexe/romevi-server",
        "mod-v{version}",
        "ROME VI mod {version} (for players)",
        True,
        "**For players: ROME VI as a mod for your game runtime.** Download `romevi.dll` below and put it in the `mods` folder of "
        "your runtime. At the first start it downloads the rest of ROME VI from romevi.net and checks its signature; then "
        "restart the game once and press **Home**. Where the folder is and what the DLL does: "
        "https://docs.romevi.net/players/other-launchers\n\n"
        "Already have ROME VI? You need nothing from here: it updates itself.\n\n"
        "Its source is this tag, in `crates/romevi-mod` (GPL-3.0-or-later).",
    ),
    "server": Product(
        "bardaexe/romevi-server",
        "server-build-{version}",
        "ROME VI server, build {version} (for server owners)",
        False,
        "**For people who run a server of their own.** To play you need the mod, not this: "
        "https://github.com/bardaexe/romevi-server/releases/latest\n\n"
        "How to set a server up and update it: https://docs.romevi.net/owners/updating. The same build is the container image "
        "`ghcr.io/bardaexe/romevi-server:{version}`.",
    ),
    "launcher": Product(
        "bardaexe/romevi-client",
        "v{version}",
        "ROME VI launcher {version}",
        True,
        "**The ROME VI launcher.** `romevi.exe` is for Windows, `romevi.AppImage` for Linux. Already have it? It updates itself.",
    ),
    "client": Product(
        "bardaexe/romevi-client-artifacts",
        "v{version}",
        "ROME VI game build {version}",
        True,
        "**You don't have to download this.** The ROME VI launcher installs and updates this game build by itself, and it starts "
        "only from there: https://github.com/bardaexe/romevi-client/releases/latest\n\n"
        "No game files are in it. `SOURCE.txt` in the package names the commits it was built from.",
    ),
}
FOOTER = (
    "---\nThe same files as on https://portal.romevi.net/downloads. `" + SUMS + "` has their SHA-256: `sha256sum -c " + SUMS + "`"
)


class Refused(Exception):
    """This release cannot be made as asked, and why."""


class Missing(Refused):
    """There is no such thing at that address."""


def send(make_request, take, timeout):
    """What `take` makes of the answer. `make_request` makes the request anew for each try."""
    for pause in (*PAUSES, None):
        try:
            with urllib.request.urlopen(make_request(), timeout=timeout) as answer:
                return take(answer)
        except urllib.error.HTTPError as error:
            problem = f"HTTP {error.code} {error.read().decode(errors='replace')[:400]}"
            if error.code == NOT_FOUND:
                raise Missing(problem) from error
            if error.code < SERVER_FAILS and error.code != TOO_MANY_REQUESTS:
                raise Refused(problem) from error
        except OSError as error:
            problem = str(error)
        if pause is None:
            raise Refused(problem)
        print(f"github-release: {problem}; trying again in {pause} s", file=sys.stderr, flush=True)
        time.sleep(pause)


def sha256_of(path):
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(CHUNK), b""):
            digest.update(chunk)
    return digest.hexdigest()


# --- The portal ---


def ask_portal(path):
    request = urllib.request.Request(f"{PORTAL}/api/v1{path}", headers={"User-Agent": "romevi-release"})
    return send(lambda: request, json.load, ASK_TIMEOUT)


def published(product, version):
    """The version's files on the Release channel, one for each system, and whether it is the newest."""
    query = urllib.parse.urlencode({"product": product, "channel": "release"})
    listed = [r for r in ask_portal(f"/downloads/history?{query}") if r["product"] == product and r["channel"] == "release"]
    found = sorted((r for r in listed if r["version"] == version), key=lambda r: r["platform"])
    if not found:
        raise Refused(f"the portal has no {product} {version} on Release")
    newest = max((r["version"] for r in listed), key=lambda text: tuple(map(int, text.split("."))))
    return found, newest == version


def fetch(release, folder):
    """The release's file as the portal gives it to a player, checked."""
    name = release["file_name"]
    if Path(name).name != name:
        raise Refused(f"{name!r} is no file name")
    link = ask_portal(f"/downloads/{release['id']}")["url"]
    link = link if link.startswith("https://") else PORTAL + link
    path = folder / name

    def save(answer):
        with path.open("wb") as file:
            shutil.copyfileobj(answer, file, CHUNK)

    send(lambda: urllib.request.Request(link, headers={"User-Agent": "romevi-release"}), save, FILE_TIMEOUT)
    if path.stat().st_size != release["size"] or sha256_of(path) != release["sha256"]:
        raise Refused(f"{name}: the download is not what the portal lists")
    return path


def files_of(product, releases, folder):
    """The files of the GitHub release, their checksums' file last."""
    paths = [fetch(release, folder) for release in releases]
    if product == "mod":
        (package,) = paths
        dll = folder / FIRST_DLL
        with zipfile.ZipFile(package) as archive:
            dll.write_bytes(archive.read(f"mods/{FIRST_DLL}"))
        paths = [dll]
    sums = folder / SUMS
    sums.write_text("".join(f"{sha256_of(path)}  {path.name}\n" for path in paths), encoding="utf-8", newline="\n")
    return [*paths, sums]


# --- GitHub ---


class GitHub:
    def __init__(self, repository, token):
        self.root = f"{GITHUB}/repos/{repository}"
        self.token = token

    def headers(self, **more):
        headers = {"Accept": "application/vnd.github+json", "User-Agent": "romevi-release", **more}
        if self.token:
            headers["Authorization"] = f"Bearer {self.token}"
        return headers

    def call(self, method, path, body=None):
        data = None if body is None else json.dumps(body).encode()
        make = lambda: urllib.request.Request(f"{self.root}{path}", data=data, method=method, headers=self.headers())
        return send(make, lambda answer: json.loads(answer.read() or b"null"), ASK_TIMEOUT)

    def tagged(self, tag):
        """The commit a tag is on; none when there is no such tag."""
        try:
            at = self.call("GET", f"/git/ref/tags/{tag}")["object"]
        except Missing:
            return None
        while at["type"] == "tag":
            at = self.call("GET", f"/git/tags/{at['sha']}")["object"]
        return at["sha"]

    def release(self, tag):
        """The tag's release, drafts included; none when there is none."""
        page = 1
        while listed := self.call("GET", f"/releases?per_page={PER_PAGE}&page={page}"):
            for release in listed:
                if release["tag_name"] == tag:
                    return release
            page += 1
        return None

    def upload(self, release, path):
        url = f"{release['upload_url'].split('{')[0]}?{urllib.parse.urlencode({'name': path.name})}"
        size = str(path.stat().st_size)

        def request():
            # Closed with the request; a second try reads the file from its start.
            headers = self.headers(**{"Content-Type": "application/octet-stream", "Content-Length": size})
            return urllib.request.Request(url, data=path.open("rb"), method="POST", headers=headers)

        asset = send(request, json.load, FILE_TIMEOUT)
        if asset.get("digest") not in (None, f"sha256:{sha256_of(path)}"):
            raise Refused(f"GitHub has another {path.name} than was sent")


def is_same(asset, path):
    digest = asset.get("digest")
    whole = asset["state"] == "uploaded" and asset["size"] == path.stat().st_size
    return whole and digest in (None, f"sha256:{sha256_of(path)}")


def to_upload(release, files):
    """The files that are not there yet, and the assets that have to go first."""
    there = {asset["name"]: asset for asset in release["assets"]}
    missing, stale = [], []
    for path in files:
        asset = there.get(path.name)
        if asset and is_same(asset, path):
            continue
        if asset:
            # An upload that broke off, or the sums before another system's file came.
            if not release["draft"] and asset["state"] == "uploaded" and path.name != SUMS:
                raise Refused(f"{path.name} of {release['tag_name']} is another file than the portal's: look at it by hand")
            stale.append(asset)
        missing.append(path)
    return missing, stale


def body_of(product, version, notes):
    return f"{product.intro.replace('{version}', version)}\n\n{notes.strip()}\n\n{FOOTER}\n"


def make(github, product, version, commit, notes, newest, files):
    tag, title = product.tag.format(version=version), product.title.format(version=version)
    at = github.tagged(tag)
    if at is None:
        # Through this address and not with the release: it works for a commit that changed a workflow too.
        github.call("POST", "/git/refs", {"ref": f"refs/tags/{tag}", "sha": commit})
    elif at != commit:
        raise Refused(f"the tag {tag} is on {at}, not on {commit}")
    release = github.release(tag)
    if release is None:
        text = {"tag_name": tag, "name": title, "body": body_of(product, version, notes), "draft": True}
        release = github.call("POST", "/releases", text)
    missing, stale = to_upload(release, files)
    for asset in stale:
        github.call("DELETE", f"/releases/assets/{asset['id']}")
    for path in missing:
        print(f"uploading {path.name} ({path.stat().st_size / 1e6:.1f} MB)", flush=True)
        github.upload(release, path)
    if release["draft"]:
        # An older version made afterwards never takes "Latest" from the newest one.
        latest = "true" if product.latest and newest else "false"
        release = github.call("PATCH", f"/releases/{release['id']}", {"draft": False, "make_latest": latest})
        print(f"made {release['html_url']}")
    else:
        print(f"{release['html_url']} " + ("got the files that were missing" if missing else "is whole already"))


def run(argv, environment, github=GitHub):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("product", choices=sorted(PRODUCTS))
    parser.add_argument("version")
    parser.add_argument("commit")
    parser.add_argument("--dry-run", action="store_true")
    given = parser.parse_args(argv)
    if not VERSION.match(given.version) or not COMMIT.match(given.commit):
        raise Refused("a version reads 15 or 1.0.1, and a commit has 40 characters")
    product = PRODUCTS[given.product]
    repository = environment.get("GITHUB_REPOSITORY", product.repository)
    if repository != product.repository:
        raise Refused(f"{given.product} is released in {product.repository}, not in {repository}")
    token = environment.get("GITHUB_TOKEN")
    if not token and not given.dry_run:
        raise Refused("GITHUB_TOKEN is not set")
    releases, newest = published(given.product, given.version)
    with tempfile.TemporaryDirectory() as folder:
        files = files_of(given.product, releases, Path(folder))
        notes = releases[0]["notes"]
        if given.dry_run:
            print(f"{product.tag.format(version=given.version)} on {given.commit} in {repository}, latest: {product.latest and newest}")
            print(f"# {product.title.format(version=given.version)}\n\n{body_of(product, given.version, notes)}")
            print(files[-1].read_text(encoding="utf-8"))
            return
        make(github(repository, token), product, given.version, given.commit, notes, newest, files)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    try:
        run(sys.argv[1:], os.environ)
    except (Refused, KeyError, ValueError, zipfile.BadZipFile) as error:
        sys.exit(f"github-release: {error}")
