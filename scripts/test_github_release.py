# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""python -m unittest discover -s scripts -p "test_github_release.py" """

import contextlib
import hashlib
import importlib.util
import io
import unittest
import zipfile
from pathlib import Path
from unittest import mock

SPEC = importlib.util.spec_from_file_location("github_release", Path(__file__).with_name("github-release.py"))
script = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(script)

COMMIT = "a" * 40


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def packed(dll):
    file = io.BytesIO()
    with zipfile.ZipFile(file, "w") as archive:
        archive.writestr("mods/romevi.dll", dll)
    return file.getvalue()


class Portal:
    """What the portal lists and serves."""

    def __init__(self):
        self.listed, self.files = [], {}

    def put(self, product, version, platform, name, data):
        key = f"{product}-{version}-{platform}"
        self.files[key] = data
        self.listed.insert(0, {
            "id": key, "product": product, "channel": "release", "platform": platform, "version": version,
            "file_name": name, "size": len(data), "sha256": sha256(data), "notes": f"notes of {version}",
        })

    def ask(self, path):
        if path.startswith("/downloads/history"):
            return self.listed
        return {"url": f"https://storage/{path.rsplit('/', 1)[1]}"}

    def send(self, make_request, take, timeout):
        return take(io.BytesIO(self.files[make_request().full_url.rsplit("/", 1)[1]]))


class Hub(script.GitHub):
    """GitHub's side, kept in memory."""

    def __init__(self):
        self.tags, self.releases, self.changes, self.fail_at = {}, [], [], None

    def __call__(self, repository, token):
        return self

    def tagged(self, tag):
        return self.tags.get(tag)

    def release(self, tag):
        return next((r for r in self.releases if r["tag_name"] == tag), None)

    def call(self, method, path, body=None):
        self.changes.append(f"{method} {path}")
        if path == "/git/refs":
            self.tags[body["ref"].removeprefix("refs/tags/")] = body["sha"]
        elif path == "/releases":
            self.releases.append({**body, "id": len(self.releases), "assets": [], "html_url": body["tag_name"]})
            return self.releases[-1]
        elif method == "DELETE":
            for release in self.releases:
                release["assets"] = [a for a in release["assets"] if str(a["id"]) != path.rsplit("/", 1)[1]]
        else:
            release = self.releases[int(path.rsplit("/", 1)[1])]
            release.update(body)
            return release

    def upload(self, release, path):
        self.changes.append(f"upload {path.name}")
        if path.name == self.fail_at:
            raise script.Refused("away")
        data = path.read_bytes()
        assert path.name not in {a["name"] for a in release["assets"]}, "GitHub refuses a second file of a name"
        release["assets"].append({
            "id": f"{release['id']}-{path.name}", "name": path.name, "state": "uploaded", "size": len(data),
            "digest": f"sha256:{sha256(data)}", "data": data,
        })


class Releases(unittest.TestCase):
    def setUp(self):
        self.portal, self.hub = Portal(), Hub()
        for name, stand_in in (("ask_portal", self.portal.ask), ("send", self.portal.send)):
            patch = mock.patch.object(script, name, stand_in)
            patch.start()
            self.addCleanup(patch.stop)

    def run_for(self, product, version, commit=COMMIT, **environment):
        with contextlib.redirect_stdout(io.StringIO()):
            script.run([product, version, commit], {"GITHUB_TOKEN": "t", **environment}, self.hub)
        return self.hub.releases[-1]

    def names(self, release):
        return [asset["name"] for asset in release["assets"]]

    def test_the_mod_is_the_dll_alone_and_the_latest(self):
        self.portal.put("mod", "1.0.1", "windows", "romevi-mod-windows.zip", packed(b"dll"))
        release = self.run_for("mod", "1.0.1")
        self.assertEqual(self.hub.tags, {"mod-v1.0.1": COMMIT})
        self.assertEqual(self.names(release), ["romevi.dll", "SHA256SUMS.txt"])
        self.assertEqual(release["assets"][1]["data"].decode(), f"{sha256(b'dll')}  romevi.dll\n")
        self.assertEqual((release["draft"], release["make_latest"]), (False, "true"))
        self.assertIn("notes of 1.0.1", release["body"])

    def test_the_server_is_never_the_latest(self):
        self.portal.put("server", "15", "windows", "romevi-server-windows.zip", b"w")
        self.portal.put("server", "15", "linux", "romevi-server-linux.zip", b"l")
        release = self.run_for("server", "15")
        self.assertEqual(self.names(release), ["romevi-server-linux.zip", "romevi-server-windows.zip", "SHA256SUMS.txt"])
        self.assertEqual((release["tag_name"], release["make_latest"]), ("server-build-15", "false"))
        self.assertIn("romevi-server:15`", release["body"])

    def test_an_older_version_does_not_become_the_latest(self):
        self.portal.put("launcher", "3.0.9", "windows", "romevi.exe", b"old")
        self.portal.put("launcher", "3.0.10", "windows", "romevi.exe", b"new")
        self.assertEqual(self.run_for("launcher", "3.0.9")["make_latest"], "false")
        self.assertEqual(self.run_for("launcher", "3.0.10")["make_latest"], "true")

    def test_a_second_run_changes_nothing(self):
        self.portal.put("client", "0.1.33", "windows", "romevi-game-windows.zip", b"game")
        self.run_for("client", "0.1.33")
        self.hub.changes.clear()
        self.run_for("client", "0.1.33")
        self.assertEqual(self.hub.changes, [])

    def test_a_run_that_broke_off_is_gone_on_with(self):
        self.portal.put("launcher", "3.0.1", "windows", "romevi.exe", b"w")
        self.portal.put("launcher", "3.0.1", "linux", "romevi.AppImage", b"l")
        self.hub.fail_at = "romevi.exe"
        with self.assertRaises(script.Refused):
            self.run_for("launcher", "3.0.1")
        self.assertTrue(self.hub.releases[0]["draft"])
        self.hub.releases[0]["assets"].append({"id": "half", "name": "romevi.exe", "state": "starter", "size": 0, "digest": None})
        self.hub.fail_at = None
        release = self.run_for("launcher", "3.0.1")
        self.assertEqual(self.names(release), ["romevi.AppImage", "romevi.exe", "SHA256SUMS.txt"])
        self.assertEqual((len(self.hub.releases), release["draft"]), (1, False))

    def test_a_system_published_later_is_added(self):
        self.portal.put("launcher", "3.0.1", "windows", "romevi.exe", b"w")
        self.run_for("launcher", "3.0.1")
        self.portal.put("launcher", "3.0.1", "linux", "romevi.AppImage", b"l")
        release = self.run_for("launcher", "3.0.1")
        self.assertEqual(self.names(release), ["romevi.exe", "romevi.AppImage", "SHA256SUMS.txt"])
        self.assertEqual(release["assets"][-1]["data"].decode().count("\n"), 2)

    def test_a_published_file_is_never_replaced(self):
        self.portal.put("launcher", "3.0.1", "windows", "romevi.exe", b"w")
        release = self.run_for("launcher", "3.0.1")
        release["assets"][0]["digest"] = "sha256:other"
        with self.assertRaisesRegex(script.Refused, "another file"):
            self.run_for("launcher", "3.0.1")

    def test_what_is_refused(self):
        self.portal.put("server", "15", "windows", "romevi-server-windows.zip", b"w")
        refused = (
            ("not on the portal", ("server", "16"), {}),
            ("no version", ("server", "15; x"), {}),
            ("no commit", ("server", "15", "main"), {}),
            ("another repository", ("server", "15"), {"GITHUB_REPOSITORY": "somebody/fork"}),
        )
        for name, given, environment in refused:
            with self.subTest(name), self.assertRaises(script.Refused):
                self.run_for(*given, **environment)
        self.hub.tags["server-build-15"] = "b" * 40
        with self.assertRaisesRegex(script.Refused, "is on"):
            self.run_for("server", "15")
        self.portal.files["server-15-windows"] = b"x"
        with self.assertRaisesRegex(script.Refused, "not what the portal lists"):
            self.run_for("server", "15")
        self.assertEqual(self.hub.releases, [])


if __name__ == "__main__":
    unittest.main()
