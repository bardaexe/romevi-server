# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Tests for release-notes.py: python -m unittest discover -s scripts -p "test_*.py"."""

import importlib.util
import pathlib
import unittest

spec = importlib.util.spec_from_file_location("release_notes", pathlib.Path(__file__).with_name("release-notes.py"))
notes = importlib.util.module_from_spec(spec)
spec.loader.exec_module(notes)

TRAILERS = "\n\nCo-Authored-By: Somebody <somebody@example.com>\nSession: 1"


class Notes(unittest.TestCase):
    def test_a_group_is_in_the_line_or_above_it_and_a_line_may_go_on(self):
        inline = "Subject\n\nPatch notes:\n- Fixed: One thing,\n  told in two lines.\n- New: Another." + TRAILERS
        self.assertEqual(notes.notes_of(inline), [("Fixed", "One thing, told in two lines."), ("New", "Another.")])
        above = "Subject\n\nPatch notes:\nFixed\n- One thing,\n  told in two lines.\n**New**\n- Another." + TRAILERS
        self.assertEqual(notes.notes_of(above), notes.notes_of(inline))

    def test_none_says_nothing_and_a_commit_without_notes_is_its_subject(self):
        self.assertEqual(notes.notes_of("Subject\n\nPatch notes: none" + TRAILERS), [])
        self.assertEqual(notes.notes_of("Subject [skip ci]" + TRAILERS), [("Under the hood", "Subject")])

    def test_names_that_are_not_ours_do_not_reach_players(self):
        told = notes.written(["S\n\nPatch notes:\n- New: Home opens the overlay."])
        self.assertEqual(told, "**New**\n- Home opens the overlay.")


if __name__ == "__main__":
    unittest.main()
