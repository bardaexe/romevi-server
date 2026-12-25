# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Tests for mod-package.py: python -m unittest discover -s scripts -p "test_*.py"."""

import contextlib
import hashlib
import importlib.util
import io
import pathlib
import tempfile
import unittest
import zipfile

spec = importlib.util.spec_from_file_location("mod_package", pathlib.Path(__file__).with_name("mod-package.py"))
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

KEY = "A" * 43
INPUTS = "ab" * 32


class Package(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.root = pathlib.Path(self.folder.name)
        self.built = self.root / "built"
        self.put("built/romevi_client.dll", b"client")
        self.put("built/romevi_script_plugin.dll", b"lua")
        self.put("built/romevi-nui.exe", b"nui")
        self.put("built/romevi-nui-start.exe", b"start")
        self.put("built/romevi.dll", b"first " + KEY.encode())
        self.put("nui/plugins/gst.dll", b"plugin")
        self.put("licenses/THIRD-PARTY-LICENSES-romevi-client.txt", b"theirs")
        self.put("licenses/THIRD-PARTY-LICENSES-romevi-mod.txt", b"the first file's")
        self.put("fetched/launcher/romevi.exe", b"launcher " + KEY.encode())

    def put(self, name, content):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)

    def pack(self, version="1.0.0", keys=(KEY,)):
        out = self.root / "out"
        with contextlib.redirect_stdout(io.StringIO()):
            mod.pack(version, self.root / "fetched", out, self.built, self.root / "nui", self.root / "licenses", "c0ffee", INPUTS, list(keys))
        return zipfile.ZipFile(out / mod.PACKAGE)

    def refused(self, words, **given):
        with self.assertRaises(mod.Refused) as refusal:
            self.pack(**given)
        self.assertIn(words, str(refusal.exception))

    def test_the_list_names_every_file_and_the_same_content_gives_the_same_package(self):
        with self.pack() as package:
            names = package.namelist()
            sums = package.read("SHA256SUMS").decode()
        self.assertEqual(len(sums.splitlines()), len(names) - 1)
        for name in ("framework/romevi-client.dll", "framework/romevi-lua.dll", "framework/nui/plugins/gst.dll", "launcher/romevi.exe", "mods/romevi.dll", "LICENSE"):
            self.assertIn(f"  {name}\n", sums)
        self.assertNotIn("manifest.jws", names)
        first = (self.root / "out" / mod.PACKAGE).read_bytes()
        self.pack().close()
        self.assertEqual(first, (self.root / "out" / mod.PACKAGE).read_bytes())

    def test_the_first_dll_is_used_again_until_its_source_changes_and_the_list_only_grows(self):
        old = b"earlier " + KEY.encode()
        gone = "cd" * 32
        self.put("fetched/earlier/romevi.dll", old)
        self.put("fetched/earlier/known.sha256", f"{gone}\n{hashlib.sha256(old).hexdigest()}\n".encode())
        self.put("fetched/earlier/built-from.txt", f"{INPUTS}\n0ldc0de\n".encode())
        with self.pack() as package:
            self.assertEqual(package.read("mods/romevi.dll"), old)
            self.assertEqual(package.read("mods/built-from.txt").decode().split(), [INPUTS, "0ldc0de"])
        self.assertEqual((self.root / "out" / "github" / "romevi.dll").read_bytes(), old)
        self.assertEqual((self.root / "out" / "github" / "SHA256SUMS.txt").read_text(), f"{hashlib.sha256(old).hexdigest()}  romevi.dll\n")
        with self.pack() as package:
            self.assertEqual(package.read("mods/known.sha256").decode().splitlines(), [gone, hashlib.sha256(old).hexdigest()])
        self.put("fetched/earlier/built-from.txt", b"other\n0ldc0de\n")
        with self.pack() as package:
            new = package.read("mods/romevi.dll")
            self.assertEqual(new, (self.built / "romevi.dll").read_bytes())
            self.assertEqual(package.read("mods/built-from.txt").decode().split(), [INPUTS, "c0ffee"])
            self.assertEqual(package.read("mods/known.sha256").decode().splitlines(), [gone, hashlib.sha256(old).hexdigest(), hashlib.sha256(new).hexdigest()])

    def test_what_players_could_never_use_is_refused(self):
        self.refused("no release key", keys=())
        self.refused("does not carry the release key", keys=("B" * 43,))
        self.refused("X.Y.Z", version="1.0")
        self.put("fetched/launcher/romevi.exe", b"an older launcher")
        self.refused("launcher/romevi.exe does not carry")
        self.put("fetched/launcher/romevi.exe", KEY.encode())
        self.put("built/romevi.dll", KEY.encode() + mod.TEST_DLL)
        self.refused("built to try a package")
        (self.built / "romevi-nui.exe").unlink()
        self.refused("not there")

    def test_the_first_dll_has_an_archive_of_its_own(self):
        self.pack().close()
        with zipfile.ZipFile(self.root / "out" / mod.FIRST_DLL_PACKAGE) as archive:
            self.assertEqual(sorted(archive.namelist()), ["ADDITIONAL-TERMS.md", "LICENSE.txt", "README.txt", "licenses/THIRD-PARTY-LICENSES-romevi-mod.txt", "mods/romevi.dll"])
            self.assertEqual(archive.read("mods/romevi.dll"), (self.built / "romevi.dll").read_bytes())


class Sources(unittest.TestCase):
    def test_keys_and_the_oldest_launcher_are_read_from_the_code(self):
        self.assertEqual(mod.release_keys("const RELEASE_KEYS: &[&str] = &[];"), [])
        self.assertEqual(mod.release_keys(f'const RELEASE_KEYS: &[&str] = &[\n    "{KEY}",\n];'), [KEY])
        self.assertEqual(mod.least_launcher("const LEAST: Version = Version([3, 0, 0, 0]);"), (3, 0, 0))
        self.assertGreaterEqual(mod.least_launcher(mod.LEAST_IN.read_text(encoding="utf-8")), (3, 0, 0))

    def test_a_list_of_hashes_holds_nothing_else(self):
        self.assertEqual(mod.known_hashes("# made by hand\n" + "AB" * 32 + "\n\n"), ["ab" * 32])
        with self.assertRaises(mod.Refused):
            mod.known_hashes("romevi.dll")


if __name__ == "__main__":
    unittest.main()
