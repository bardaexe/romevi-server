#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Tests of generate.py: python -m unittest discover tools/unlocks

The test that the table in the repository is the catalog's needs the catalog: the
ROMEVI_CATALOG environment variable, else a romevi-docs checkout beside this repository. It is
skipped without one."""

import os
import subprocess
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import generate  # noqa: E402

CATALOG = Path(
    os.environ.get("ROMEVI_CATALOG")
    or Path(__file__).resolve().parents[3] / "romevi-docs/content/catalog/catalog.json"
)


def named(name, **more):
    return {"name": name, "hash": f"0x{generate.joaat(name):08X}", "stats": {}, **more}


def catalog(**lists):
    empty = dict.fromkeys(
        ("weapon_specs", "weapon_attachments", "vehicle_parts", "clothing", "styles"), ()
    )
    return {**empty, **lists}


class Kinds(unittest.TestCase):
    def kinds(self, more=(), **lists):
        return generate.kinds_by_id(catalog(**lists), list(more))

    def test_the_hash_is_the_game_s(self):
        self.assertEqual(generate.joaat("weaponspec_shotgun_pumpaction_default"), 0xF238661C)

    def test_a_vehicle_part_is_its_shop_item(self):
        part = named("akane_bonnet_01", **{"class": "bonnet"})
        unsold = named("akane_bonnet_02", **{"class": "bonnet"})
        part["stats"]["Item"] = "vehiclemod_akane_bonnet_01"
        self.assertEqual(
            self.kinds(vehicle_parts=[part, unsold]),
            {generate.joaat("vehiclemod_akane_bonnet_01"): "unlock_vehicle_parts"},
        )

    def test_slots_and_classes_have_their_kinds(self):
        for slot, kind in {
            "livery": "liveries",
            "slot 0x46268FEE": "liveries",
            "rims": "wheels",
            "respray_ext_roof": "paints",
            "slot 0x7E462AEC": "paints",
            "exhaust": "parts",
        }.items():
            self.assertEqual(generate.part_kind(slot), f"unlock_vehicle_{kind}", slot)
        for name, kind in {
            "kit": "unlock_weapons",
            "decoration": "unlock_weapon_skins",
            "material_wood": "unlock_weapon_skins",
            "optic": "unlock_weapon_attachments",
        }.items():
            self.assertEqual(generate.attachment_kind({"class": name}), kind, name)

    def test_what_an_edition_brings_is_left_out(self):
        edition = named("costume_s01_bonus_se_wardrobe_fr1_000")
        edition["stats"]["Elements"] = ["garment_theirs", "garment_shared"]
        other = named("costume_other")
        other["stats"]["Elements"] = ["garment_shared"]
        garments = [named("garment_theirs"), named("garment_shared")]
        tattoo = {**named(generate.EDITION_TATTOOS[0]), "name": None, "class": "Tattoos"}
        self.assertEqual(
            set(self.kinds(clothing=[edition, other, *garments], styles=[tattoo])),
            {generate.joaat("costume_other"), generate.joaat("garment_shared")},
        )

    def test_items_outside_the_catalog_have_the_kind_their_name_says(self):
        for name, kind in {
            "weaponspec_melee_wrench_01a": "unlock_weapons",
            "vehiclemod_cmm_livery_camo_fracture_001": "unlock_vehicle_liveries",
            "vehiclemod_cmn_mf_premix_cream": "unlock_vehicle_paints",
            "vehiclemod_cmn_lights_roof_lightbar_large_x2_02": "unlock_vehicle_parts",
            "cosmetic_mpr_gen_facefull_001": "unlock_makeup",
            "cosmetic_s01_tattoo_award_racing_001_001": "unlock_tattoos",
        }.items():
            self.assertEqual(self.kinds([name]), {generate.joaat(name): kind}, name)
        self.assertEqual(generate.more_items("# why\n\none\ntwo\n"), ["one", "two"])

    def test_one_id_of_two_kinds_is_an_error(self):
        with self.assertRaises(SystemExit) as raised:
            self.kinds(weapon_specs=[named("twice")], clothing=[named("twice")])
        self.assertIn("unlock_weapons and unlock_clothing", str(raised.exception))

    def test_the_records_are_sorted(self):
        table = {0x0200: "unlock_hair", 0x0100: "unlock_weapons"}
        self.assertEqual(generate.encode(table), bytes([0, 1, 0, 0, 0, 0, 2, 0, 0, 8]))

    @unittest.skipUnless(CATALOG.is_file(), "no catalog here")
    def test_the_table_is_the_catalog_s(self):
        script = Path(__file__).resolve().parent / "generate.py"
        run = subprocess.run([sys.executable, script, CATALOG, "--check"], capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stdout + run.stderr)


if __name__ == "__main__":
    unittest.main()
