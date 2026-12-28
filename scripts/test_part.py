# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""python -m unittest discover -s scripts -p "test_part.py" """

import contextlib
import hashlib
import io
import os
import tempfile
import unittest
import zipfile
from pathlib import Path

import part

COMMIT = "a" * 40
OTHER = "b" * 40
REPOSITORY = "owner/project"
ENVIRONMENT = {
    "GITHUB_EVENT_NAME": "push",
    "GITHUB_REPOSITORY": REPOSITORY,
    "GITHUB_SHA": COMMIT,
    "GITHUB_TOKEN": "t",
    "GITHUB_WORKFLOW_REF": f"{REPOSITORY}/.github/workflows/release.yml@refs/heads/main",
}


def zipped(folder):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as archive:
        for file in folder.iterdir():
            archive.write(file, file.name)
    return out.getvalue()


class StandIn:
    """GitHub with runs, each with artifacts by name."""

    def __init__(self, *runs):
        self.repository = REPOSITORY
        self.listed = [
            {"id": at, "event": "push", "head_sha": COMMIT, "head_repository": {"full_name": REPOSITORY}, **run} for at, run in enumerate(runs)
        ]
        self.asked = []

    def __call__(self, _environment):
        return self

    def runs(self, workflow, commit):
        self.asked.append((workflow, commit))
        return self.listed

    def artifacts(self, run, name):
        archive = self.listed[run].get("archive")
        if archive is None:
            return []
        digest = self.listed[run].get("digest") or "sha256:" + hashlib.sha256(archive).hexdigest()
        return [{"id": run, "name": name, "expired": self.listed[run].get("expired", False), "digest": digest}]

    def archive(self, artifact):
        return self.listed[artifact]["archive"]


class Parts(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.silent = contextlib.redirect_stderr(io.StringIO())
        self.silent.__enter__()
        self.addCleanup(self.silent.__exit__, None, None, None)
        quiet = contextlib.redirect_stdout(io.StringIO())
        quiet.__enter__()
        self.addCleanup(quiet.__exit__, None, None, None)

    def packed(self, name="server", inputs=None, commit=COMMIT, content=b"program"):
        source = self.root / "server.zip"
        source.write_bytes(content)
        folder = Path(tempfile.mkdtemp(dir=self.root))
        part.pack(name, folder, {"version": "15"} if inputs is None else inputs, [source], commit)
        return folder

    def look(self, github, inputs=None, **environment):
        folder = self.root / "found"
        have = part.look("server", folder, inputs or {"version": "15"}, {**ENVIRONMENT, **environment}, github)
        self.assertEqual(have, folder.exists() and (folder / "server.zip").read_bytes() == b"program")
        return have

    def test_a_part_of_an_earlier_run_of_the_commit_is_found(self):
        github = StandIn({}, {"archive": zipped(self.packed())})
        self.assertTrue(self.look(github))
        self.assertEqual(github.asked, [("release.yml", COMMIT)])

    def test_nothing_is_taken_from_a_pull_request_a_fork_or_another_commit(self):
        archive = zipped(self.packed())
        for run in ({"event": "pull_request"}, {"head_repository": {"full_name": "someone/project"}}, {"head_repository": None}, {"head_sha": OTHER}):
            self.assertFalse(self.look(StandIn({"archive": archive, **run})), run)
        self.assertFalse(self.look(StandIn({"archive": archive}), GITHUB_EVENT_NAME="pull_request"))

    def test_a_part_made_otherwise_or_damaged_is_not_used(self):
        good = zipped(self.packed())
        damaged = self.packed()
        (damaged / "server.zip").write_bytes(b"another")
        emptied = self.packed()
        (emptied / "server.zip").unlink()
        for run in (
            {"archive": zipped(self.packed(inputs={"version": "14"}))},
            {"archive": zipped(self.packed(inputs={}))},
            {"archive": zipped(self.packed(commit=OTHER))},
            {"archive": zipped(self.packed(name="other"))},
            {"archive": zipped(damaged)},
            {"archive": zipped(emptied)},
            {"archive": b"no zip"},
            {"archive": good, "expired": True},
            {"archive": good, "digest": "sha256:0"},
        ):
            self.assertFalse(self.look(StandIn(run)), run)
        # The next run's is taken then.
        self.assertTrue(self.look(StandIn({"archive": b"no zip"}, {"archive": good})))

    def test_github_away_means_the_work_is_done_again(self):
        class Away(StandIn):
            def runs(self, workflow, commit):
                raise OSError("away")

        self.assertFalse(self.look(Away()))

    def test_open_refuses_what_is_missing_or_does_not_fit(self):
        folder = self.packed()
        part.pack("tested", folder, {}, [], COMMIT)
        inputs = {"version": "15"}
        part.open_parts(folder, ["server", "tested"], inputs, COMMIT)
        for needed, given, commit in ((["image"], inputs, COMMIT), ([], {"version": "16"}, COMMIT), ([], inputs, OTHER), ([], inputs, None)):
            with self.assertRaises(part.Unfit):
                part.open_parts(folder, needed, given, commit)
        (folder / "server.zip").write_bytes(b"another")
        with self.assertRaises(part.Unfit):
            part.open_parts(folder, [], inputs, COMMIT)

    def test_the_command_line_packs_and_opens(self):
        file = self.root / "a.zip"
        file.write_bytes(b"a")
        folder = str(self.root / "out")
        environment = {"GITHUB_SHA": COMMIT}
        part.main(["pack", "a", folder, str(file), "--input", "version=1"], environment)
        part.main(["open", folder, "--part", "a", "--input", "version=1"], environment)
        with self.assertRaises(SystemExit):
            part.main(["open", folder, "--input", "version=2"], environment)

    def test_storage_does_not_get_the_token(self):
        request = part.urllib.request.Request("https://api.github.com/x", headers={"Authorization": "Bearer t"})
        following = part.WithoutToken().redirect_request(request, None, 302, "Found", {}, "https://storage.example.com/x")
        self.assertFalse(following.has_header("Authorization"))


if __name__ == "__main__":
    os.chdir(Path(__file__).parent)
    unittest.main()
