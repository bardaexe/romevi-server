#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""The finished parts of a release run, so another run of the same commit goes on where one failed.

    python scripts/part.py find <name> <folder> [--input KEY=VALUE ...] >> "$GITHUB_OUTPUT"
    python scripts/part.py pack <name> <folder> [FILE ...] [--input KEY=VALUE ...]
    python scripts/part.py open <folder> [--part NAME] [--input KEY=VALUE ...]

A part is an artifact of a job that succeeded: its files and `part.<name>.json`, which names the
commit, the inputs it was made with (the version, say) and each file's SHA-256.

- `pack` puts the files and that list into <folder>, for actions/upload-artifact with the same name.
  Without files the part only says that something succeeded for this commit (the tests).
- `find` looks for the part among the runs of this workflow for this very commit, the newest first,
  and unpacks it into <folder>. It prints `have=true` only when the commit, the inputs and every
  checksum fit; whatever else there is or goes wrong prints `have=false`, and the job does its work.
  Only runs that a push or a person of this repository started count, never a pull request's.
- `open` checks every part in <folder> before it is used, and fails when one is not what it says it
  is, was made from another commit or with other inputs, or when one named with --part is missing.

`find` reads GITHUB_TOKEN (permission actions: read) and what GitHub sets for each job. Standard
library only.
"""

import argparse
import hashlib
import io
import json
import os
import shutil
import sys
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

TRUSTED_EVENTS = ("push", "workflow_dispatch")
RUNS_LOOKED_AT = 20
TIMEOUT = 60
CHUNK = 1 << 20


class Unfit(Exception):
    """A part that cannot be used, and why."""


def sha256_of(path):
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(CHUNK), b""):
            digest.update(chunk)
    return digest.hexdigest()


def manifest_name(name):
    return f"part.{name}.json"


def pack(name, folder, inputs, files, commit):
    folder.mkdir(parents=True, exist_ok=True)
    listed = {}
    for file in map(Path, files):
        if file.name in listed or not file.is_file():
            sys.exit(f"part: {file} is missing or named twice")
        target = folder / file.name
        if file.resolve() != target.resolve():
            shutil.copyfile(file, target)
        listed[file.name] = sha256_of(target)
    manifest = {"part": name, "commit": commit, "inputs": inputs, "files": listed}
    (folder / manifest_name(name)).write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")


def check(manifest_file, inputs, commit):
    """The part's name; raises Unfit unless it is from `commit`, made with `inputs`, and whole. Only
    the inputs a part names are compared, so parts with different ones can be opened together."""
    try:
        manifest = json.loads(manifest_file.read_text(encoding="utf-8"))
        name, files, made_with = manifest["part"], dict(manifest["files"]), dict(manifest["inputs"])
    except (OSError, ValueError, KeyError, TypeError) as error:
        raise Unfit(f"{manifest_file.name} cannot be read ({error})") from error
    if manifest_file.name != manifest_name(name):
        raise Unfit(f"{manifest_file.name} is the list of {name}")
    if not commit or manifest.get("commit") != commit:
        raise Unfit(f"{name} was made from {manifest.get('commit')}, not {commit}")
    for key, value in made_with.items():
        if inputs.get(key) != value:
            raise Unfit(f"{name} was made with {key}={value}, not {inputs.get(key)}")
    for file, expected in files.items():
        path = manifest_file.parent / file
        if Path(file).name != file or not path.is_file() or sha256_of(path) != expected:
            raise Unfit(f"{file} of {name} is missing or not what it was")
    return name


def open_parts(folder, needed, inputs, commit):
    found = set()
    for manifest_file in sorted(folder.glob("part.*.json")):
        name = check(manifest_file, inputs, commit)
        found.add(name)
        print(f"part: {name} is whole and from this commit")
    missing = set(needed) - found
    if missing:
        raise Unfit(f"missing: {', '.join(sorted(missing))}")


class WithoutToken(urllib.request.HTTPRedirectHandler):
    """An artifact's address leads to storage, which must not get the token."""

    def redirect_request(self, request, *rest):
        following = super().redirect_request(request, *rest)
        if following is not None:
            following.remove_header("Authorization")
        return following


class GitHub:
    def __init__(self, environment):
        self.api = environment.get("GITHUB_API_URL", "https://api.github.com")
        self.repository = environment["GITHUB_REPOSITORY"]
        self.token = environment["GITHUB_TOKEN"]
        self.opener = urllib.request.build_opener(WithoutToken)

    def read(self, path, **query):
        url = f"{self.api}/repos/{self.repository}/{path}"
        if query:
            url += "?" + urllib.parse.urlencode(query)
        headers = {"Authorization": f"Bearer {self.token}", "Accept": "application/vnd.github+json", "User-Agent": "romevi-release"}
        with self.opener.open(urllib.request.Request(url, headers=headers), timeout=TIMEOUT) as response:
            return response.read()

    def runs(self, workflow, commit):
        return json.loads(self.read(f"actions/workflows/{workflow}/runs", head_sha=commit, per_page=RUNS_LOOKED_AT))["workflow_runs"]

    def artifacts(self, run, name):
        return json.loads(self.read(f"actions/runs/{run}/artifacts", name=name))["artifacts"]

    def archive(self, artifact):
        return self.read(f"actions/artifacts/{artifact}/zip")


def trusted(run, repository, commit):
    return (
        run.get("event") in TRUSTED_EVENTS
        and run.get("head_sha") == commit
        and (run.get("head_repository") or {}).get("full_name") == repository
    )


def unpack(archive, artifact, name, folder, inputs, commit):
    digest = artifact.get("digest")
    if digest and digest != "sha256:" + hashlib.sha256(archive).hexdigest():
        raise Unfit("the download is not what GitHub has")
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    with zipfile.ZipFile(io.BytesIO(archive)) as opened:
        if any(Path(entry).name != entry for entry in opened.namelist()):
            raise Unfit("it holds folders")
        opened.extractall(folder)
    manifest_file = folder / manifest_name(name)
    check(manifest_file, inputs, commit)
    if json.loads(manifest_file.read_text(encoding="utf-8"))["inputs"] != inputs:
        raise Unfit("it was made with other inputs")


def find(github, name, folder, inputs, commit, workflow):
    """The id of the run whose part is in `folder` now; none when there is none that fits."""
    for run in github.runs(workflow, commit):
        if not trusted(run, github.repository, commit):
            continue
        for artifact in github.artifacts(run["id"], name):
            if artifact.get("name") != name or artifact.get("expired"):
                continue
            try:
                unpack(github.archive(artifact["id"]), artifact, name, folder, inputs, commit)
                return run["id"]
            except (Unfit, OSError, ValueError, zipfile.BadZipFile) as error:
                print(f"part: {name} of run {run['id']} is not used: {error}", file=sys.stderr)
                shutil.rmtree(folder, ignore_errors=True)
    return None


def workflow_of(environment):
    """`owner/repository/.github/workflows/release.yml@refs/heads/main` -> `release.yml`."""
    return environment["GITHUB_WORKFLOW_REF"].split("@", 1)[0].rsplit("/", 1)[-1]


def look(name, folder, inputs, environment, github=GitHub):
    """Whether the part is there. Nothing that goes wrong here fails the job: it does its work then."""
    if environment.get("GITHUB_EVENT_NAME") not in TRUSTED_EVENTS:
        return False
    try:
        run = find(github(environment), name, folder, inputs, environment["GITHUB_SHA"], workflow_of(environment))
    except (OSError, ValueError, KeyError) as error:
        print(f"part: {name} could not be looked for ({error}); it is made anew", file=sys.stderr)
        return False
    print(f"part: {name} " + (f"is there from run {run}" if run else "is not there yet"), file=sys.stderr)
    return run is not None


def as_inputs(pairs):
    inputs = {}
    for pair in pairs:
        key, separator, value = pair.partition("=")
        if not separator or not key:
            sys.exit(f"part: an input reads KEY=VALUE, not {pair!r}")
        inputs[key] = value
    return inputs


def main(argv, environment):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ("find", "pack", "open"):
        sub = commands.add_parser(command)
        if command != "open":
            sub.add_argument("name")
        sub.add_argument("folder", type=Path)
        sub.add_argument("--input", action="append", default=[], metavar="KEY=VALUE")
        if command == "pack":
            sub.add_argument("files", nargs="*")
        if command == "open":
            sub.add_argument("--part", action="append", default=[], metavar="NAME")
    options = parser.parse_args(argv)
    inputs = as_inputs(options.input)
    if options.command == "find":
        print(f"have={'true' if look(options.name, options.folder, inputs, environment) else 'false'}")
    elif options.command == "pack":
        pack(options.name, options.folder, inputs, options.files, environment["GITHUB_SHA"])
    else:
        try:
            open_parts(options.folder, options.part, inputs, environment.get("GITHUB_SHA"))
        except Unfit as error:
            sys.exit(f"part: {error}")


if __name__ == "__main__":
    main(sys.argv[1:], os.environ)
