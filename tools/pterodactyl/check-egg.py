#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Checks tools/pterodactyl/egg-romevi-server.json: it parses, it has the PTDL_v2 fields, its
embedded JSON parses, every line the panel replaces is once in its starter file, the guide's copy equals it, and every variable the config and the startup command use is defined.

    python tools/pterodactyl/check-egg.py
"""
import json
import re
import sys
from pathlib import Path

EGG = Path(__file__).resolve().parent / "egg-romevi-server.json"
EXAMPLES = EGG.parent.parent.parent
TOP = ["_comment", "meta", "exported_at", "name", "author", "description", "features",
       "docker_images", "file_denylist", "startup", "config", "scripts", "variables"]
CONFIG = ["files", "startup", "logs", "stop"]
INSTALL = ["script", "container", "entrypoint"]
VARIABLE = ["name", "description", "env_variable", "default_value", "user_viewable",
            "user_editable", "rules", "field_type"]


def main():
    problems = []
    egg = json.loads(EGG.read_text(encoding="utf-8"))
    problems += [f"missing top-level {key}" for key in TOP if key not in egg]
    if egg.get("meta", {}).get("version") != "PTDL_v2":
        problems.append("meta.version is not PTDL_v2")
    if not re.fullmatch(r"[^@\s]+@[^@\s]+\.[^@\s]+", egg.get("author", "")):
        problems.append("author must be an email address")
    if not egg.get("docker_images"):
        problems.append("no docker_images")
    config = egg.get("config", {})
    problems += [f"missing config.{key}" for key in CONFIG if key not in config]
    for key in ("files", "startup", "logs"):
        try:
            json.loads(config.get(key, ""))
        except ValueError as error:
            problems.append(f"config.{key} is not JSON: {error}")
    install = egg.get("scripts", {}).get("installation", {})
    problems += [f"missing scripts.installation.{key}" for key in INSTALL if key not in install]
    names = set()
    for variable in egg.get("variables", []):
        problems += [f"variable {variable.get('name')} lacks {key}" for key in VARIABLE if key not in variable]
        names.add(variable.get("env_variable"))
        if not isinstance(variable.get("user_viewable"), bool) or not isinstance(variable.get("user_editable"), bool):
            problems.append(f"{variable.get('env_variable')}: user_viewable and user_editable must be booleans")
        if not variable.get("rules"):
            problems.append(f"{variable.get('env_variable')} has no rules")
    used = set(re.findall(r"server\.build\.env\.([A-Z_]+)", config.get("files", "")))
    used |= set(re.findall(r"\{\{([A-Z_]+)\}\}", egg.get("startup", "")))
    problems += [f"{name} is used but not a variable" for name in sorted(used - names)]
    if "server.build.default.port" not in config.get("files", ""):
        problems.append("the port is not written into server.toml")
    for file, rule in json.loads(config.get("files", "{}")).items():
        starter = EXAMPLES / file.replace(".toml", ".example.toml")
        lines = starter.read_text(encoding="utf-8").splitlines()
        for start, line in rule.get("find", {}).items():
            found = sum(1 for known in lines if known.startswith(start))
            if found != 1:
                problems.append(f"{starter.name} has {found} lines that start with `{start}`, not one")
            if not line.startswith(start):
                problems.append(f"{file}: the line for `{start}` does not start with it")
    if not config.get("stop"):
        problems.append("no stop command")
    if "-----BEGIN" in EGG.read_text(encoding="utf-8") or re.search(r"romevi_sk_[A-Za-z0-9]{6,}", EGG.read_text(encoding="utf-8")):
        problems.append("the egg holds something that looks like a key")
    guide = (EGG.parent.parent.parent / "docs" / "site" / "owners" / "pterodactyl.md").read_text(encoding="utf-8")
    blocks = re.findall(r"```json\n(.*?)\n```", guide, re.DOTALL)
    if len(blocks) != 1:
        problems.append(f"the guide must hold exactly one json block, it has {len(blocks)}")
    elif blocks[0] != EGG.read_text(encoding="utf-8").rstrip("\n"):
        problems.append("the guide's json block differs from the egg: run build-egg.py")
    for problem in problems:
        print("egg:", problem)
    if problems:
        sys.exit(1)
    print(f"{EGG.name}: ok ({len(egg['variables'])} variables)")


main()
