#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Patch notes for a release, from the commits since the product's last release tag.

    python scripts/release-notes.py <product name> <version> [previous tag] > notes.md

Claude Haiku 5.5 turns the commits into notes for players (about a cent a release), with the
`anthropic` package installed and a Claude credential: in CI, Workload Identity Federation (the
workflow's GitHub token is exchanged for a short-lived Claude token: ANTHROPIC_FEDERATION_RULE_ID,
ANTHROPIC_ORGANIZATION_ID and ANTHROPIC_IDENTITY_TOKEN_FILE; no stored key); elsewhere
ANTHROPIC_API_KEY or an `ant auth login` profile. Without one, or if the call fails, the notes
are the commit subjects. Correct them on the portal with publish-to-portal.py's `notes` command.
"""

import os
import re
import subprocess
import sys

MODEL = os.environ.get("NOTES_MODEL", "claude-haiku-5-5")
# Never named in anything players read: taken out of a line, never the line itself.
HIDDEN = re.compile(r"\b(darner|cnf|victory)\b", re.IGNORECASE)
# The portal keeps notes of at most this many characters (releases.notes) and refuses longer ones.
NOTES_MOST = 20000

SYSTEM = (
    "You write patch notes for players of ROME VI, a multiplayer mod. You get every commit since "
    "the last release. Cover every commit: none may be left out, however small or internal. Write "
    "plain English as a markdown bullet list, grouped under the bold labels New, Improved, Fixed "
    "and Under the hood (internal work: build, tests, tooling, code cleanup), using only the "
    "groups that have something. One bullet per change; commits that make one change together "
    "may share a bullet. No heading, no version line, no links, no commit hashes, no preamble."
)


def commits(previous):
    # Every commit since the last release; with none yet, every commit there is.
    span = [f"{previous}..HEAD"] if previous else []
    out = subprocess.run(["git", "log", "--no-merges", "--format=%s%n%b%n---", *span], capture_output=True, text=True)
    if out.returncode != 0:
        out = subprocess.run(["git", "log", "--no-merges", "--format=%s%n%b%n---"], capture_output=True, text=True, check=True)
    return re.sub(r"(?m)^Co-Authored-By:.*$\n?", "", out.stdout).strip()


def fallback(log):
    subjects = [block.strip().splitlines()[0] for block in log.split("---") if block.strip()]
    return "\n".join(f"- {s}" for s in subjects) or "- Maintenance and fixes."


def claude(product, version, log):
    # An empty ANTHROPIC_* variable still takes its place in the SDK's credential order.
    for name in [n for n, v in os.environ.items() if n.startswith("ANTHROPIC_") and not v.strip()]:
        del os.environ[name]
    token_file = os.environ.get("ANTHROPIC_IDENTITY_TOKEN_FILE", "")
    federated = all(os.environ.get(n) for n in ("ANTHROPIC_FEDERATION_RULE_ID", "ANTHROPIC_ORGANIZATION_ID")) and (
        os.environ.get("ANTHROPIC_IDENTITY_TOKEN") or (token_file and os.path.getsize(token_file) if os.path.isfile(token_file) else False)
    )
    if not (federated or os.environ.get("ANTHROPIC_API_KEY") or os.environ.get("ANTHROPIC_PROFILE")):
        print("No Claude credential: the notes are the commit list", file=sys.stderr)
        return None
    try:
        import anthropic
    except ImportError:
        print("The anthropic package is not installed: the notes are the commit list", file=sys.stderr)
        return None
    try:
        client = anthropic.Anthropic(timeout=120.0)
    except Exception as error:  # noqa: BLE001 - no usable credential: the commit list
        print(f"No Claude client ({error}): the notes are the commit list", file=sys.stderr)
        return None
    try:
        response = client.messages.create(
            model=MODEL,
            max_tokens=16000,
            output_config={"effort": "low"},
            system=SYSTEM,
            messages=[{"role": "user", "content": f"Patch notes for {product} {version}. The commits:\n\n{log}"}],
        )
    except anthropic.AuthenticationError:
        print("Claude refused the credential: the notes are the commit list", file=sys.stderr)
        return None
    except anthropic.RateLimitError:
        print("Claude is rate limited: the notes are the commit list", file=sys.stderr)
        return None
    except anthropic.APIStatusError as error:
        print(f"Claude answered HTTP {error.status_code} ({error.message}): the notes are the commit list", file=sys.stderr)
        return None
    except anthropic.APIConnectionError:
        print("Could not reach Claude: the notes are the commit list", file=sys.stderr)
        return None
    except Exception as error:  # noqa: BLE001 - e.g. a refused sign-in: never stop a release
        print(f"Claude failed ({type(error).__name__}: {error}): the notes are the commit list", file=sys.stderr)
        return None
    if response.stop_reason == "refusal":
        print("Claude declined: the notes are the commit list", file=sys.stderr)
        return None
    if response.stop_reason == "max_tokens":
        print("Claude's notes were cut short: the notes are the commit list", file=sys.stderr)
        return None
    text = "".join(block.text for block in response.content if block.type == "text").strip()
    return text or None


def main(argv):
    if len(argv) < 2:
        sys.exit(__doc__)
    product, version = argv[0], argv[1]
    previous = argv[2] if len(argv) > 2 and argv[2] else None
    log = commits(previous)
    notes = claude(product, version, log) or fallback(log)
    notes = "\n".join(re.sub(r"  +", " ", HIDDEN.sub("", line)).rstrip() for line in notes.splitlines()).strip()
    print(fitted(notes or "- Maintenance and fixes."))


def fitted(notes):
    # Notes longer than the portal keeps lose their last lines, the oldest commits, to one line
    # that counts them.
    if len(notes) <= NOTES_MOST:
        return notes
    lines = notes.splitlines()
    kept = []
    for count, line in enumerate(lines):
        rest = f"- And {len(lines) - count} earlier changes."
        if len("\n".join([*kept, line, rest])) > NOTES_MOST:
            return "\n".join([*kept, rest])
        kept.append(line)
    return "\n".join(kept)


if __name__ == "__main__":
    main(sys.argv[1:])
