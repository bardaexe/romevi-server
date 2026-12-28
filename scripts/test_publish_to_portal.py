# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""python -m unittest discover -s scripts -p "test_publish_to_portal.py": against a stand-in portal."""

import contextlib
import importlib.util
import io
import json
import os
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("publish", Path(__file__).with_name("publish-to-portal.py"))
publish = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(publish)

KIND = {"product": "server", "channel": "dev", "platform": "linux", "version": "15"}


class Portal(BaseHTTPRequestHandler):
    def do_GET(self):
        self.answer(200, self.server.releases)

    def do_PUT(self):
        self.server.stored = self.body()
        self.answer(200, {})

    def do_POST(self):
        body = json.loads(self.body())
        if self.path.endswith("/uploads"):
            return self.answer(200, {"url": f"{self.server.origin}/storage", "storage_key": "k"})
        if any(all(body[key] == release[key] for key in KIND) for release in self.server.releases):
            return self.answer(409, {"error": "release_exists"})
        self.server.releases.append(body)
        # The release is made, but its maker may not hear of it.
        lost, self.server.loses_answers = self.server.loses_answers, 0
        return self.answer(502 if lost else 200, {"id": "r1"})

    def body(self):
        return self.rfile.read(int(self.headers.get("Content-Length", 0)))

    def answer(self, status, value):
        text = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(text)))
        self.end_headers()
        self.wfile.write(text)

    def log_message(self, *_):
        pass


class Publishing(unittest.TestCase):
    def setUp(self):
        self.portal = HTTPServer(("127.0.0.1", 0), Portal)
        self.portal.origin = f"http://127.0.0.1:{self.portal.server_port}"
        self.portal.releases, self.portal.stored, self.portal.loses_answers = [], None, 0
        threading.Thread(target=self.portal.serve_forever, daemon=True).start()
        self.addCleanup(self.portal.server_close)
        self.addCleanup(self.portal.shutdown)
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.file = Path(temporary.name) / "server.zip"
        self.file.write_bytes(b"package")
        before = dict(os.environ)
        self.addCleanup(lambda: (os.environ.clear(), os.environ.update(before)))
        os.environ.update(PORTAL_RELEASE_TOKEN="t", PORTAL_API_ORIGIN=self.portal.origin)
        publish.PAUSES = (0, 0)

    def publish(self, source="a"):
        said = io.StringIO()
        with contextlib.redirect_stdout(said), contextlib.redirect_stderr(io.StringIO()):
            publish.main(["server", "dev", "linux", "15", str(self.file), "--source", source])
        return said.getvalue()

    def test_a_release_is_published_once(self):
        self.assertIn("published server 15", self.publish())
        self.assertEqual(self.portal.stored, b"package")
        self.portal.stored = None
        self.assertIn("already", self.publish())
        self.assertIsNone(self.portal.stored)
        self.assertEqual(len(self.portal.releases), 1)

    def test_a_lost_answer_is_no_failure(self):
        self.portal.loses_answers = 1
        self.assertIn("is on the portal now", self.publish())
        self.assertEqual(len(self.portal.releases), 1)

    def test_the_version_of_another_commit_is_not_taken(self):
        self.publish()
        with self.assertRaises(SystemExit) as refused:
            self.publish("b")
        self.assertIn("start a new run", str(refused.exception))


if __name__ == "__main__":
    unittest.main()
