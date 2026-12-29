# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Tests for publish-to-vicemods.py: python -m unittest discover -s scripts -p "test_*.py"."""

import contextlib
import hashlib
import importlib.util
import io
import json
import os
import pathlib
import tempfile
import unittest
import unittest.mock
import urllib.error

spec = importlib.util.spec_from_file_location("publish_to_vicemods", pathlib.Path(__file__).with_name("publish-to-vicemods.py"))
publish = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publish)

CONTENT = b"0123456789"
PART = 4


class Site:
    """Stands in for their API: answers as its description says, and keeps what it was sent."""

    def __init__(self, versions=(), received=(), away=0):
        self.listed, self.received, self.away = list(versions), list(received), away
        self.asked, self.parts, self.keys = [], {}, []

    def __call__(self, request, timeout):
        path = request.full_url.removeprefix(publish.API)
        if self.away:
            self.away -= 1
            raise urllib.error.HTTPError(request.full_url, 503, "away", {}, io.BytesIO(b"away"))
        self.asked.append(f"{request.method} {path}")
        if request.method == "POST":
            self.keys.append(request.get_header("Idempotency-key"))
        return io.BytesIO(self.answer(request, path))

    def answer(self, request, path):
        if path.endswith("/versions"):
            return json.dumps(self.listed if request.method == "GET" else {"id": "v1", "status": "draft"}).encode()
        if path.endswith("/uploads"):
            about = json.loads(request.data)
            assert about["sha256"] == hashlib.sha256(CONTENT).hexdigest() and about["size"] == len(CONTENT)
            return json.dumps({"uploadId": "u1", "partSize": PART, "partCount": 3, "receivedParts": self.received}).encode()
        if "/parts/" in path:
            n = int(path.rsplit("/", 1)[1])
            self.parts[n] = request.data
            return json.dumps({"n": n, "etag": f"e{n}"}).encode()
        if path.endswith("/complete"):
            self.completed = json.loads(request.data)["parts"]
            return b'{"processingId": "p1"}'
        return b""


class Publish(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.package = pathlib.Path(folder.name) / "romevi.vmod"
        self.package.write_bytes(CONTENT)

    def send(self, site):
        client = publish.ViceMods("token", open_url=site, sleep=lambda _: None)
        with contextlib.redirect_stderr(io.StringIO()):
            return publish.publish(client, "p", "1.2.3", self.package, "notes")

    def test_a_new_version_is_made_uploaded_in_parts_and_handed_in(self):
        site = Site(away=2)
        self.assertIn("handed in", self.send(site))
        self.assertEqual(b"".join(site.parts[n] for n in (1, 2, 3)), CONTENT)
        self.assertEqual(site.completed, [{"n": n, "etag": f"e{n}"} for n in (1, 2, 3)])
        self.assertEqual(site.asked[-1], "POST /versions/v1/submit")
        self.assertEqual(len(set(site.keys)), len(site.keys))

    def test_a_version_they_have_is_left_alone(self):
        for status in ("processing", "in_review", "changes_requested", "published", "rejected", "yanked"):
            site = Site([{"id": "v0", "version": "1.2.3", "status": status}])
            self.assertIn(status, self.send(site))
            self.assertEqual(site.asked, ["GET /projects/p/versions"])

    def test_a_draft_is_gone_on_with_and_parts_they_have_are_not_sent_again(self):
        site = Site([{"id": "v0", "version": "1.2.3", "status": "draft"}], received=[{"n": 1, "etag": "e1"}])
        self.send(site)
        self.assertNotIn("POST /projects/p/versions", site.asked)
        self.assertEqual(sorted(site.parts), [2, 3])
        self.assertEqual(site.asked[-1], "POST /versions/v0/submit")

    def test_a_refusal_is_told_without_the_token(self):
        def refuse(request, timeout):
            raise urllib.error.HTTPError(request.full_url, 403, "no", {}, io.BytesIO(b"not yours"))

        with self.assertRaises(publish.Refused) as refusal:
            publish.ViceMods("the-token", open_url=refuse).versions("p")
        self.assertIn("not yours", str(refusal.exception))
        self.assertNotIn("the-token", str(refusal.exception))

    def test_without_a_token_or_a_project_nothing_is_sent(self):
        for token, project in (("", "p"), ("t", "")):
            said = io.StringIO()
            with unittest.mock.patch.dict(os.environ, {"VICEMODS_TOKEN": token}), contextlib.redirect_stdout(said):
                publish.main([project, "1.2.3", str(self.package)])
            self.assertIn("nothing is sent", said.getvalue())


if __name__ == "__main__":
    unittest.main()
