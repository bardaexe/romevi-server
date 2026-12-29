#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Send a version to Vice Mods VI, for its review.

    python scripts/publish-to-vicemods.py <project id> <version> <package.vmod> [--notes FILE]

Needs VICEMODS_TOKEN: a token of the project's owner with the scope `versions:write`. Without the token
or the project's id nothing is sent, which is no error. A version they have already is left alone; a
draft that an earlier try left behind is gone on with. Ends when the version is handed in: how their
review went stands on the project's page. Standard library only.
"""

import hashlib
import json
import os
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

API = "https://api.vicemods6.com/v1"
# The pauses before the second try and the ones after it, in seconds.
PAUSES = (5, 20, 60)
TOO_MANY_REQUESTS = 429
SERVER_FAILS = 500
CHANGELOG_MAX = 20_000
# A version in one of these states has not been handed in yet.
UNFINISHED = ("draft", "uploading")
JSON_TIMEOUT = 60
PART_TIMEOUT = 600


class Refused(Exception):
    pass


class ViceMods:
    def __init__(self, token, open_url=urllib.request.urlopen, sleep=time.sleep):
        self.token, self.open_url, self.sleep = token, open_url, sleep

    def ask(self, method, path, body=None, timeout=JSON_TIMEOUT):
        """The answer to a request, tried again while the site is away. Never prints the token."""
        raw = isinstance(body, bytes)
        data = body if raw or body is None else json.dumps(body).encode()
        headers = {"Authorization": f"Bearer {self.token}", "User-Agent": "romevi-release", "Accept": "application/json"}
        if data is not None:
            headers["Content-Type"] = "application/octet-stream" if raw else "application/json"
        if method == "POST":
            # The same for every try of this request, so that none is done twice.
            headers["Idempotency-Key"] = os.urandom(16).hex()
        for pause in (*PAUSES, None):
            request = urllib.request.Request(API + path, data=data, method=method, headers=headers)
            try:
                with self.open_url(request, timeout=timeout) as answer:
                    text = answer.read()
                return json.loads(text) if text.strip() else None
            except urllib.error.HTTPError as error:
                problem = f"{method} {path}: HTTP {error.code} {error.read().decode(errors='replace')[:400]}"
                if error.code < SERVER_FAILS and error.code != TOO_MANY_REQUESTS:
                    raise Refused(problem) from error
            except OSError as error:
                problem = f"{method} {path}: {error}"
            if pause is None:
                raise Refused(problem)
            print(f"vicemods: {problem}; trying again in {pause} s", file=sys.stderr, flush=True)
            self.sleep(pause)

    def versions(self, project):
        """The project's versions. Their API does not say whether the list comes in an envelope."""
        answer = self.ask("GET", f"/projects/{project}/versions")
        if isinstance(answer, dict):
            answer = next((value for value in answer.values() if isinstance(value, list)), None)
        if not isinstance(answer, list):
            raise Refused("their list of versions is not one this script knows")
        return answer

    def upload(self, version_id, package):
        content = package.read_bytes()
        about = {"filename": package.name, "size": len(content), "sha256": hashlib.sha256(content).hexdigest(), "role": "primary"}
        upload = self.ask("POST", f"/versions/{version_id}/uploads", about)
        at = f"/uploads/{upload['uploadId']}"
        size = upload["partSize"]
        parts = {part["n"]: part["etag"] for part in upload.get("receivedParts", [])}
        for n in range(1, upload["partCount"] + 1):
            if n not in parts:
                part = self.ask("PUT", f"{at}/parts/{n}", content[(n - 1) * size : n * size], PART_TIMEOUT)
                parts[n] = part["etag"]
        self.ask("POST", f"{at}/complete", {"parts": [{"n": n, "etag": parts[n]} for n in sorted(parts)]})


def publish(site, project, version, package, notes):
    before = next((one for one in site.versions(project) if one.get("version") == version), None)
    if before and before["status"] not in UNFINISHED:
        return f"{version} is there already ({before['status']})"
    if not before:
        about = {"version": version, "channel": "release", "changelogMd": notes[:CHANGELOG_MAX]}
        before = site.ask("POST", f"/projects/{project}/versions", about)
    site.upload(before["id"], package)
    site.ask("POST", f"/versions/{before['id']}/submit")
    return f"{version} is handed in for their review"


def main(argv):
    notes = ""
    if "--notes" in argv:
        at = argv.index("--notes")
        notes = Path(argv[at + 1]).read_text(encoding="utf-8")
        del argv[at : at + 2]
    if len(argv) != 3:
        sys.exit(__doc__)
    project, version, package = argv
    token = os.environ.get("VICEMODS_TOKEN", "").strip()
    if not token or not project.strip():
        print("vicemods: no token or no project set, nothing is sent")
        return
    try:
        print(f"vicemods: {publish(ViceMods(token), project.strip(), version, Path(package), notes)}")
    except (Refused, KeyError, OSError) as error:
        sys.exit(f"vicemods: {error}")


if __name__ == "__main__":
    main(sys.argv[1:])
