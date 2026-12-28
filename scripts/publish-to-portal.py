#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Publish a file on the portal's Downloads page (and to the launcher's updater).

    python scripts/publish-to-portal.py <product> <channel> <platform> <version> <file> [--notes FILE] [--source COMMITS]
    python scripts/publish-to-portal.py notes <release id> <notes FILE>   (replace a release's notes)

product: launcher | build | server; channel: release | dev;
platform: windows | linux | macos | any. The file is published under its own name. --source
records what it was built from (scripts/next-build.py numbers builds by it).

Asks the API for an upload link, sends the file straight to storage, then registers it with
its size and SHA-256. A version the portal has already from the same source is left as it is, so a
second try after a failure is harmless; one from another source is refused. A network or a portal that
is away is tried again a few times. Needs PORTAL_RELEASE_TOKEN (the environment, or deploy/.env) and talks to
PORTAL_API_ORIGIN (default https://api.romevi.net). Standard library only.
"""

import hashlib
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# The pauses before the second try and the ones after it, in seconds.
PAUSES = (5, 20, 60)
TOO_MANY_REQUESTS = 429
SERVER_FAILS = 500
CONFLICT = 409


def setting(name, default=None):
    if os.environ.get(name):
        return os.environ[name].strip()
    env = ROOT / "deploy" / ".env"
    if env.is_file():
        for line in env.read_text(encoding="utf-8").splitlines():
            key, sep, value = line.partition("=")
            if sep and key.strip() == name:
                return value.strip().strip('"').strip("'")
    return default


class Refused(Exception):
    """The portal or its storage said no; another try would hear the same."""

    def __init__(self, status, text):
        super().__init__(f"HTTP {status} {text}")
        self.status = status


def send(make_request, timeout):
    """The answer's body. `make_request` makes the request anew for each try."""
    for pause in (*PAUSES, None):
        try:
            with urllib.request.urlopen(make_request(), timeout=timeout) as response:
                return response.read()
        except urllib.error.HTTPError as error:
            text = error.read().decode(errors="replace")[:400]
            if error.code < SERVER_FAILS and error.code != TOO_MANY_REQUESTS:
                raise Refused(error.code, text) from error
            problem = f"HTTP {error.code} {text}"
        except OSError as error:
            problem = str(error)
        if pause is None:
            sys.exit(f"publish: {problem}")
        print(f"publish: {problem}; trying again in {pause} s", file=sys.stderr, flush=True)
        time.sleep(pause)


def call(method, url, token, body=None):
    headers = {"Authorization": f"Bearer {token}", "Content-Type": "application/json", "User-Agent": "romevi-release"}
    data = None if body is None else json.dumps(body).encode()
    return json.loads(send(lambda: urllib.request.Request(url, data=data, method=method, headers=headers), 60))


def call_or_exit(method, url, token, body):
    try:
        return call(method, url, token, body)
    except Refused as error:
        sys.exit(f"{method} {url}: {error}")


def is_there(releases, kind, source):
    """Whether this very release is on the portal; exits when the version is another commit's."""
    for release in releases:
        if any(release.get(key) != kind[key] for key in ("product", "channel", "platform", "version")):
            continue
        if source and release.get("source") and release["source"] != source:
            sys.exit(f"publish: {kind['product']} {kind['version']} ({kind['channel']}, {kind['platform']}) is on the portal already, from {release['source']} and not {source}: start a new run, which takes the next version")
        return True
    return False


def upload(path, size, url):
    def request():
        # Closed with the request; a second try reads the file from its start.
        return urllib.request.Request(url, data=path.open("rb"), method="PUT", headers={"Content-Length": str(size)})

    send(request, 3600)


def main(argv):
    notes = ""
    if "--notes" in argv:
        at = argv.index("--notes")
        notes = Path(argv[at + 1]).read_text(encoding="utf-8")
        del argv[at : at + 2]
    source = None
    if "--source" in argv:
        at = argv.index("--source")
        source = argv[at + 1]
        del argv[at : at + 2]
    token = setting("PORTAL_RELEASE_TOKEN")
    if not token:
        sys.exit("PORTAL_RELEASE_TOKEN is not set (environment or deploy/.env)")
    api = setting("PORTAL_API_ORIGIN", "https://api.romevi.net").rstrip("/") + "/api/v1"
    if len(argv) == 3 and argv[0] == "notes":
        text = Path(argv[2]).read_text(encoding="utf-8")
        release = call_or_exit("PATCH", f"{api}/releases/{argv[1]}", token, {"notes": text})
        print(f"notes updated for {release['product']} {release['version']} ({release['platform']})")
        return
    if len(argv) != 5:
        sys.exit(__doc__)
    product, channel, platform, version, file = argv
    path = Path(file)

    kind = {"product": product, "channel": channel, "platform": platform, "version": version, "file_name": path.name}
    list_url = f"{api}/releases?{urllib.parse.urlencode({'product': product})}"
    if is_there(call_or_exit("GET", list_url, token, None), kind, source):
        print(f"{product} {version} ({channel}, {platform}) is on the portal already")
        return

    digest = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    size = path.stat().st_size
    link = call_or_exit("POST", f"{api}/releases/uploads", token, kind)
    print(f"uploading {path.name} ({size / 1e6:.1f} MB)...", flush=True)
    try:
        upload(path, size, link["url"])
    except Refused as error:
        sys.exit(f"upload: {error}")

    release = {**kind, "storage_key": link["storage_key"], "size": size, "sha256": digest.hexdigest(), "notes": notes, "source": source}
    try:
        published = call("POST", f"{api}/releases", token, release)
    except Refused as error:
        # A try whose answer was lost had worked.
        if error.status == CONFLICT and is_there(call_or_exit("GET", list_url, token, None), kind, source):
            print(f"{product} {version} ({channel}, {platform}) is on the portal now")
            return
        sys.exit(f"POST {api}/releases: {error}")
    print(f"published {product} {version} ({channel}, {platform}): {published['id']}")


if __name__ == "__main__":
    main(sys.argv[1:])
