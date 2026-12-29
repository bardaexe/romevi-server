# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Tests for vice-mods-package.py: python -m unittest discover -s scripts -p "test_*.py"."""

import contextlib
import hashlib
import importlib.util
import io
import json
import pathlib
import tempfile
import unittest
import zipfile

spec = importlib.util.spec_from_file_location("vice_mods_package", pathlib.Path(__file__).with_name("vice-mods-package.py"))
vice = importlib.util.module_from_spec(spec)
spec.loader.exec_module(vice)

VERSION = "1.2.3"
ID = "someone/rome-vi"
HOME = f"native/romevi/{VERSION}"


class Package(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = pathlib.Path(folder.name)
        for name in ("romevi_client.dll", "romevi_script_plugin.dll", "romevi-nui.exe", "romevi-nui-start.exe"):
            self.put(f"built/{name}", name.encode())
        self.put("nui/plugins/gst.dll", b"plugin")
        self.put("licenses/THIRD-PARTY-LICENSES-romevi-mod.txt", b"theirs")
        self.put("romevi.exe", b"launcher")

    def put(self, name, content):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
        return path

    def lay(self):
        root = self.root
        return vice.lay(VERSION, root / "stage", root / "romevi.exe", root / "built", root / "nui", root / "licenses", "c0ffee")

    def pack(self, dll):
        with contextlib.redirect_stdout(io.StringIO()):
            return vice.pack(VERSION, self.root / "stage", self.put("romevi.dll", dll), self.root / "out", ID, "**New**\n- A thing.")

    def refused(self, words, dll):
        with self.assertRaises(vice.Refused) as refusal:
            self.pack(dll)
        self.assertIn(words, str(refusal.exception))

    def test_the_package_brings_all_of_it_and_the_dll_knows_the_list(self):
        packed = self.lay().encode()
        dll = b"dll vm6_mod_query " + packed
        # A copy of an earlier try is not what goes out.
        self.put(f"stage/{HOME}/mods/romevi.dll", b"earlier")
        with zipfile.ZipFile(self.pack(dll)) as package:
            sums = package.read(f"{HOME}/SHA256SUMS")
            self.assertEqual(packed.decode(), f"{VERSION} {hashlib.sha256(sums).hexdigest()}")
            for line in sums.decode().splitlines():
                sha256, name = line.split("  ", 1)
                self.assertEqual(hashlib.sha256(package.read(f"{HOME}/{name}")).hexdigest(), sha256, name)
            self.assertNotIn("romevi.dll", sums.decode())
            self.assertEqual(package.read("native/romevi.dll"), dll)
            self.assertEqual(package.read(f"{HOME}/mods/romevi.dll"), dll)
            about = json.loads(package.read("vicemod.json"))
            self.assertIn("A thing.", package.read("CHANGELOG.md").decode())
        self.assertEqual((about["id"], about["version"]), (ID, VERSION))
        self.assertEqual(about["install"], [{"from": "native/", "to": f"game:/vicemods/plugins/{ID}/"}])
        self.assertEqual(about["native"]["entrypoints"][0]["path"], f"game:/vicemods/plugins/{ID}/romevi.dll")
        self.assertLessEqual(len(about["summary"]), 160)

    def test_an_updater_never_goes_out(self):
        good = b"vm6_mod_query " + self.lay().encode()
        self.refused("api.romevi.net", good + b"https://api.romevi.net")
        self.refused("winhttp", good + "WinHttp.dll".encode("utf-16-le"))
        self.put("romevi.exe", b"launcher /api/v1/downloads")
        self.refused("romevi.exe holds an updater", b"vm6_mod_query " + self.lay().encode())

    def test_a_dll_of_another_version_or_without_their_function_is_refused(self):
        packed = self.lay().encode()
        self.refused("not built for this version", b"vm6_mod_query 1.2.2 " + packed.split()[1])
        self.refused("vm6_mod_query", packed)

    def test_the_words_looked_for_are_in_the_source_of_the_updater(self):
        source = "".join(file.read_text(encoding="utf-8") for file in (vice.mod.ROOT / "crates" / "romevi-mod" / "src").glob("*.rs"))
        for word in vice.UPDATER_IN_DLL:
            self.assertIn(word.lower(), source.lower())


if __name__ == "__main__":
    unittest.main()
