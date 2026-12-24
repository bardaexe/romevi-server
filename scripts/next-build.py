#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Picks a build's number: plain numbers (1, 2, 3, ...), one count per product across every
channel, because a build goes to Dev first and then on to Release.

    python scripts/next-build.py [--series <major.minor>] <product> <channel> <source> [platform...] >> "$GITHUB_OUTPUT"

<source> is what the build is made from, its commits: this repository's commit first, then any
other joined by `+` (the game client: `<client commit>+<framework commit>`). The portal lists
every release of the product (GET /api/v1/releases, with PORTAL_RELEASE_TOKEN; Dev included):

- A release already made from this exact source keeps its number (a rerun).
- Else, when this commit was built for an earlier channel (dev before release), the build is
  promoted: it keeps that number and that build's whole source, so the
  same commits are built again. When this channel already has a higher number (a release made from
  another branch meanwhile), the promoted build gets the next number instead: whoever follows the
  channel takes only a higher one.
- Else the next number: one more than the highest so far (1 for the first). Releases numbered
  the old way (X.Y.Z) don't count.

With --series the builds are numbered X.Y.Z instead (the mod): <series>.0, <series>.1 and so on, by
the same rules; only releases whose version reads X.Y.Z count then. A series below a published
version is refused.

Prints `version`, `source`, `have` (the given platforms that already have this number on this
channel: nothing to publish for them) and `previous` (this repository's commit of the channel's
build before, for the patch notes; empty when there is none). Without a channel (a pull request)
nothing is published: it prints version 0 (0.0.0) and reads nothing. Talks to PORTAL_API_ORIGIN
(default https://api.romevi.net). Standard library only.
"""

import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request

ORDER = ["dev", "release"]


def number(version):
    return int(version) if version.isdigit() and not (len(version) > 1 and version.startswith("0")) else None


def series_of(text):
    """MAJOR.MINOR as two integers; exits on anything else."""
    parts = text.split(".")
    if len(parts) != 2 or any(number(part) is None for part in parts):
        sys.exit(f"next-build: a series reads MAJOR.MINOR (such as 1.0), not {text!r}")
    return tuple(number(part) for part in parts)


def order(version, series):
    """What a version is compared by; none for one that does not count."""
    if series is None:
        return number(version)
    parts = version.split(".")
    numbers = tuple(number(part) for part in parts)
    return numbers if len(parts) == 3 and None not in numbers else None


def next_version(builds, series):
    """The version after every build there is."""
    highest = max((order(r["version"], series) for r in builds), default=None)
    if series is None:
        return str((highest or 0) + 1)
    if highest and highest[:2] > series:
        sys.exit(f"next-build: version {'.'.join(map(str, highest))} is published, above the series {series[0]}.{series[1]}; raise the series")
    patch = highest[2] + 1 if highest and highest[:2] == series else 0
    return f"{series[0]}.{series[1]}.{patch}"


def commit(source):
    return (source or "").split("+", 1)[0]


def pick(releases, channel, source, platforms=(), series=None):
    """`releases`: the portal's list, newest first. Returns (version, source, have, previous)."""
    builds = [r for r in releases if order(r.get("version", ""), series) is not None]
    same = [r for r in builds if r.get("source") == source]
    stage = ORDER.index(channel) if channel in ORDER else len(ORDER)
    earlier = [
        r
        for r in builds
        if r.get("source")
        and commit(r["source"]) == commit(source)
        and r.get("channel") in ORDER
        and ORDER.index(r["channel"]) < stage
    ]
    here = [r for r in builds if r.get("channel") == channel]
    newest_here = max((order(r["version"], series) for r in here), default=None)
    published = [r for r in same if r.get("channel") == channel]
    promoted = (same or earlier)[:1]
    version = next_version(builds, series)
    if published:
        version = published[0]["version"]
    elif promoted:
        source = promoted[0]["source"]
        if newest_here is None or order(promoted[0]["version"], series) > newest_here:
            version = promoted[0]["version"]
    have = sorted({r.get("platform") for r in releases if r.get("channel") == channel and r.get("version") == version} & set(platforms))
    previous = next(
        (commit(r["source"]) for r in releases if r.get("channel") == channel and r.get("source") and commit(r["source"]) != commit(source)),
        "",
    )
    return version, source, have, previous


def listed(product):
    token = os.environ.get("PORTAL_RELEASE_TOKEN", "").strip()
    if not token:
        sys.exit("next-build: PORTAL_RELEASE_TOKEN is not set; a published build needs the portal's count")
    api = os.environ.get("PORTAL_API_ORIGIN", "https://api.romevi.net").strip().rstrip("/")
    url = f"{api}/api/v1/releases?{urllib.parse.urlencode({'product': product})}"
    request = urllib.request.Request(url, headers={"Authorization": f"Bearer {token}", "User-Agent": "romevi-release"})
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            return json.load(response)
    except (urllib.error.URLError, ValueError) as error:
        sys.exit(f"next-build: the portal's releases could not be read ({error}); not guessing a number")


def main(argv):
    series = None
    if "--series" in argv:
        at = argv.index("--series")
        if at + 1 >= len(argv):
            sys.exit(__doc__)
        series = series_of(argv[at + 1])
        argv = argv[:at] + argv[at + 2 :]
    if len(argv) < 3:
        sys.exit(__doc__)
    product, channel, source, platforms = argv[0], argv[1], argv[2], argv[3:]
    if channel:
        version, source, have, previous = pick(listed(product), channel, source, platforms, series)
    else:
        version, have, previous = "0" if series is None else "0.0.0", [], ""
    print(f"version={version}")
    print(f"source={source}")
    print(f"have={' '.join(have)}")
    print(f"previous={previous}")
    print(f"next-build: {product} build {version} ({channel or 'not published'}) from {source}", file=sys.stderr)


if __name__ == "__main__":
    main(sys.argv[1:])
