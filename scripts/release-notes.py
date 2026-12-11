#!/usr/bin/env python3
"""Patch notes for a release, from the commits since the last release tag.

    python scripts/release-notes.py <product name> <version> [previous tag] > notes.md

With GITHUB_TOKEN (a workflow with `permissions: models: read`), GitHub Models turns the
commits into short notes for players; without it, or if that fails, the notes are the commit
subjects. Standard library only. Edit the notes on the portal afterwards if needed.
"""

import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request

MODEL = os.environ.get("NOTES_MODEL", "openai/gpt-4.1-mini")
# Never named in anything players read.
HIDDEN = re.compile(r"darner|cnf|victory", re.IGNORECASE)


def commits(previous):
    span = f"{previous}..HEAD" if previous else "HEAD~30..HEAD"
    out = subprocess.run(["git", "log", "--no-merges", "--format=%s%n%b%n---", span], capture_output=True, text=True)
    if out.returncode != 0:
        out = subprocess.run(["git", "log", "--no-merges", "-30", "--format=%s%n%b%n---"], capture_output=True, text=True, check=True)
    text = re.sub(r"(?m)^Co-Authored-By:.*$\n?", "", out.stdout)
    return text.strip()[:20000]


def fallback(log):
    subjects = [block.strip().splitlines()[0] for block in log.split("---") if block.strip()]
    return "\n".join(f"- {s}" for s in subjects[:40]) or "- Maintenance and fixes."


def ai(product, version, log):
    token = os.environ.get("GITHUB_TOKEN")
    if not token:
        return None
    prompt = (
        f"Write the patch notes for {product} {version} from these commit messages.\n"
        "Players read them: plain English, a short markdown bullet list (at most 12 bullets), "
        "grouped as New, Improved and Fixed when there is something for each. Leave out "
        "refactors, tests, CI, formatting and internal details. No heading, no version line, "
        "no links, no commit hashes. If nothing affects players, write '- Maintenance and fixes.'\n\n"
        + log
    )
    body = {"model": MODEL, "messages": [{"role": "user", "content": prompt}], "max_tokens": 700, "temperature": 0.2}
    request = urllib.request.Request(
        "https://models.github.ai/inference/chat/completions",
        data=json.dumps(body).encode(),
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "romevi-release-notes",
        },
    )
    raw = b""
    try:
        with urllib.request.urlopen(request, timeout=90) as response:
            raw = response.read()
            return json.loads(raw)["choices"][0]["message"]["content"].strip()
    except urllib.error.HTTPError as error:
        print(f"GitHub Models: HTTP {error.code} {error.read()[:300]!r}; using the commit list", file=sys.stderr)
    except Exception as error:  # noqa: BLE001 - notes fall back to the commit list
        print(f"GitHub Models failed ({error}; answer {raw[:300]!r}); using the commit list", file=sys.stderr)
    return None


def main(argv):
    if len(argv) < 2:
        sys.exit(__doc__)
    product, version = argv[0], argv[1]
    previous = argv[2] if len(argv) > 2 and argv[2] else None
    log = commits(previous)
    notes = ai(product, version, log) or fallback(log)
    notes = "\n".join(line for line in notes.splitlines() if not HIDDEN.search(line)).strip()
    print((notes or "- Maintenance and fixes.")[:4000])


if __name__ == "__main__":
    main(sys.argv[1:])
