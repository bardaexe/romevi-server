#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Copies the AMP template's files into a folder, for the place they are published at.

    python tools/amp/copy-template.py branch <folder>     as they are: the branch `amp-templates`
    python tools/amp/copy-template.py official <folder>   for a pull request to AMP's own
                                                          collection: without manifest.json, and
                                                          the files fetched from its address

It writes only into <folder> and pushes nothing. tools/amp/README.md has the steps.
"""
import shutil
import sys
from pathlib import Path

TEMPLATE = Path(__file__).resolve().parent / "template"
OUR_ADDRESS = "https://raw.githubusercontent.com/bardaexe/romevi-server/amp-templates/"
COLLECTION_ADDRESS = "https://cdn-repo.c7rs.com/AMPTemplates/"
# The files that name the address the others are fetched from.
WITH_ADDRESS = ("romevi-server.kvp", "romevi-serverupdates.json")


def main():
    if len(sys.argv) != 3 or sys.argv[1] not in ("branch", "official"):
        sys.exit(__doc__)
    official, folder = sys.argv[1] == "official", Path(sys.argv[2])
    folder.mkdir(parents=True, exist_ok=True)
    for file in sorted(TEMPLATE.iterdir()):
        if official and file.name == "manifest.json":
            continue
        if official and file.name in WITH_ADDRESS:
            text = file.read_bytes().replace(OUR_ADDRESS.encode(), COLLECTION_ADDRESS.encode())
            (folder / file.name).write_bytes(text)
        else:
            shutil.copyfile(file, folder / file.name)
        print(file.name)


main()
