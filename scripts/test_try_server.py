# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Tests for try-server.py: python -m unittest discover -s scripts -p "test_*.py"."""

import importlib.util
import pathlib
import tempfile
import tomllib
import unittest

HERE = pathlib.Path(__file__).parent
spec = importlib.util.spec_from_file_location("try_server", HERE / "try-server.py")
tried = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tried)


class TryServer(unittest.TestCase):
    def test_the_starter_file_becomes_a_development_servers(self):
        starter = (HERE.parent / "server.example.toml").read_text(encoding="utf-8")
        changed = tomllib.loads(tried.for_testing(starter, 5000))
        self.assertIs(changed["server"]["development"], True)
        self.assertEqual(changed["network"]["listen"], "127.0.0.1:5000")
        self.assertEqual(changed["resources"]["start"], [tried.RESOURCES, "spawnmanager"])
        with self.assertRaises(tried.Failed):
            tried.for_testing("[server]\n", 5000)

    def test_errors_and_panics_are_found_and_warnings_are_not(self):
        for line in ("08:33:49  resource  error: chat did not start: line 1", "thread 'main' panicked at src/lib.rs:1:1:"):
            self.assertTrue(tried.WRONG.search(line), line)
        for line in ("08:33:21  server    warning: development mode: no license", "08:33:21  script    chat \u00b7 no error: fine"):
            self.assertFalse(tried.WRONG.search(line), line)

    def test_the_image_is_started_with_the_files_made_after_it_was_named(self):
        with tempfile.TemporaryDirectory() as folder:
            image = tried.Image("some:image", folder)
            self.assertFalse([part for part in image.start if "server.toml" in part])
            (pathlib.Path(folder) / "server.toml").write_text("", encoding="utf-8")
            self.assertEqual(len([part for part in image.start if "server.toml" in part]), 1)


if __name__ == "__main__":
    unittest.main()
