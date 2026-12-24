# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Tests for next-build.py: python -m unittest discover -s scripts -p "test_*.py"."""

import importlib.util
import pathlib
import unittest

spec = importlib.util.spec_from_file_location("next_build", pathlib.Path(__file__).with_name("next-build.py"))
nb = importlib.util.module_from_spec(spec)
spec.loader.exec_module(nb)


def rel(channel, version, source=None, platform="windows"):
    return {"channel": channel, "platform": platform, "version": version, "source": source}


class Pick(unittest.TestCase):
    def test_the_first_build_is_1_and_old_versions_do_not_count(self):
        old = [rel("release", "0.1.18"), rel("dev", "0.1.1")]
        self.assertEqual(nb.pick(old, "dev", "a+s"), ("1", "a+s", [], ""))

    def test_one_count_across_every_channel(self):
        listed = [rel("dev", "7", "x+s"), rel("dev", "9", "y+s"), rel("release", "5", "z+s")]
        self.assertEqual(nb.pick(listed, "dev", "n+s")[0], "10")
        self.assertEqual(nb.pick(listed, "release", "n+s")[0], "10")

    def test_a_promoted_build_keeps_its_number_and_its_framework(self):
        listed = [rel("dev", "12", "c2+s9"), rel("dev", "11", "c1+s1")]
        # c1 goes on to Release while the framework has moved to s9: still build 11, built from s1.
        self.assertEqual(nb.pick(listed, "release", "c1+s9"), ("11", "c1+s1", [], ""))
        # Not backwards: a Release commit reaching Dev later is a new build there.
        listed = [rel("release", "4", "r+s")]
        self.assertEqual(nb.pick(listed, "dev", "r+s2")[0], "5")

    def test_a_rerun_keeps_the_number_and_skips_platforms_already_published(self):
        listed = [rel("release", "3", "abc", "windows"), rel("release", "2", "old", "windows")]
        self.assertEqual(nb.pick(listed, "release", "abc", ["windows", "linux"]), ("3", "abc", ["windows"], "old"))

    def test_a_release_from_another_branch_takes_the_next_number_with_main_ahead(self):
        # main's builds went to Dev as 21 and 22; a tested older commit goes to Release.
        listed = [rel("dev", "22", "m2"), rel("dev", "21", "m1"), rel("release", "20", "old")]
        self.assertEqual(nb.pick(listed, "release", "tested"), ("23", "tested", [], "old"))
        # main's next build comes after it, on either channel.
        listed = [rel("release", "23", "tested"), *listed]
        self.assertEqual(nb.pick(listed, "dev", "m3")[0], "24")

    def test_a_promoted_build_below_the_channels_newest_gets_the_next_number(self):
        listed = [rel("release", "23", "tested"), rel("dev", "22", "m2+s1"), rel("release", "20", "old")]
        self.assertEqual(nb.pick(listed, "release", "m2+s1"), ("24", "m2+s1", [], "tested"))
        self.assertEqual(nb.pick(listed, "release", "m2+s9"), ("24", "m2+s1", [], "tested"))
        # A rerun of what this channel has keeps its number all the same.
        self.assertEqual(nb.pick(listed, "release", "old", ["windows"])[:3], ("20", "old", ["windows"]))

    def test_dev_rebuilds_with_a_newer_framework_get_a_new_number(self):
        listed = [rel("dev", "4", "c+s1")]
        self.assertEqual(nb.pick(listed, "dev", "c+s2")[:2], ("5", "c+s2"))

    def test_previous_is_the_channels_build_before_this_commit(self):
        listed = [rel("release", "6", "r6+s"), rel("dev", "8", "d8+s"), rel("release", "3", "r3+s")]
        self.assertEqual(nb.pick(listed, "release", "new+s")[3], "r6")
        self.assertEqual(nb.pick(listed, "release", "r6+s")[3], "r3")

    def test_a_series_counts_its_third_number(self):
        series = (1, 0)
        self.assertEqual(nb.pick([], "release", "a", series=series), ("1.0.0", "a", [], ""))
        listed = [rel("dev", "1.0.4", "x"), rel("release", "1.0.2", "y"), rel("release", "7", "old")]
        self.assertEqual(nb.pick(listed, "release", "n", series=series)[0], "1.0.5")
        self.assertEqual(nb.pick(listed, "release", "x", ["windows"], series), ("1.0.4", "x", [], "y"))
        self.assertEqual(nb.pick(listed, "release", "y", ["windows"], series)[2], ["windows"])
        self.assertEqual(nb.pick(listed, "release", "n", series=(1, 1))[0], "1.1.0")
        with self.assertRaises(SystemExit):
            nb.pick(listed, "release", "n", series=(0, 9))

    def test_a_series_reads_two_numbers(self):
        self.assertEqual(nb.series_of("1.0"), (1, 0))
        for wrong in ("1", "1.0.0", "1.x", "01.0"):
            with self.assertRaises(SystemExit):
                nb.series_of(wrong)


if __name__ == "__main__":
    unittest.main()
