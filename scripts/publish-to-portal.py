#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Publish a file on the portal's Downloads page (and to the launcher's updater).

    python scripts/publish-release.py <product> <channel> <platform> <version> <file> [--notes FILE] [--source COMMITS]
    python scripts/publish-release.py notes <release id> <notes FILE>   (replace a release's notes)

product: launcher | build | server; channel: release | beta | alpha | dev;
platform: windows | linux | macos | any. The file is published under its own name. --source
records what it was built from (scripts/next-build.py numbers builds by it).

Asks the API for an upload link, sends the file straight to storage, then registers it with
its size and SHA-256. Needs PORTAL_RELEASE_TOKEN (the environment, or deploy/.env) and talks to
PORTAL_API_ORIGIN (default https://api.romevi.net). Standard library only.
"""

import hashlib
import json
import os
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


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


def call(method, url, token, body):
    request = urllib.request.Request(
        url,
        data=json.dumps(body).encode(),
        method=method,
        headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json", "User-Agent": "romevi-release"},
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            return json.load(response)
    except urllib.error.HTTPError as error:
        sys.exit(f"{method} {url}: HTTP {error.code} {error.read().decode(errors='replace')[:400]}")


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
        release = call("PATCH", f"{api}/releases/{argv[1]}", token, {"notes": text})
        print(f"notes updated for {release['product']} {release['version']} ({release['platform']})")
        return
    if len(argv) != 5:
        sys.exit(__doc__)
    product, channel, platform, version, file = argv
    path = Path(file)

    digest = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    size = path.stat().st_size
    kind = {"product": product, "channel": channel, "platform": platform, "version": version, "file_name": path.name}

    link = call("POST", f"{api}/releases/uploads", token, kind)
    print(f"uploading {path.name} ({size / 1e6:.1f} MB)...", flush=True)
    with path.open("rb") as f:
        put = urllib.request.Request(link["url"], data=f, method="PUT", headers={"Content-Length": str(size)})
        try:
            urllib.request.urlopen(put, timeout=3600).close()
        except urllib.error.HTTPError as error:
            sys.exit(f"upload: HTTP {error.code} {error.read().decode(errors='replace')[:400]}")

    release = call("POST", f"{api}/releases", token, {**kind, "storage_key": link["storage_key"], "size": size, "sha256": digest.hexdigest(), "notes": notes, "source": source})
    print(f"published {product} {version} ({channel}, {platform}): {release['id']}")


if __name__ == "__main__":
    main(sys.argv[1:])
