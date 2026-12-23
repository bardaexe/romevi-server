#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

# Writes egg-romevi-server.json from the pieces below and install.sh. Run it after changing
# either: python tools/pterodactyl/build-egg.py
import json
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
GUIDE = HERE.parent.parent / "docs" / "site" / "owners" / "pterodactyl.md"
# The guide holds the egg's text in its one json code block.
GUIDE_BLOCK = re.compile(r"```json\n.*?\n```", re.DOTALL)

# What the panel writes into the .toml files on every start (Wings' "file" parser: a line that
# starts with the key is replaced by the value, so each key begins one line of its starter). Lines the owner adds are left alone.
CONFIG_FILES = {
    "server.toml": {
        "parser": "file",
        "find": {
            "listen =": 'listen = "0.0.0.0:{{server.build.default.port}}"',
            "name =": 'name = "{{server.build.env.SERVER_NAME}}"',
            "max_players =": "max_players = {{server.build.env.MAX_PLAYERS}}",
        },
    },
    "secrets.toml": {
        "parser": "file",
        "find": {
            "license_key =": 'license_key = "{{server.build.env.LICENSE_KEY}}"',
        },
    },
}

egg = {
    "_comment": "Generated file: do not edit by hand.",
    "meta": {"version": "PTDL_v2", "update_url": None},
    "exported_at": "2026-12-21T00:00:00+00:00",
    "name": "ROME VI Server",
    "author": "noreply@romevi.net",
    "description": "The dedicated server for ROME VI, a multiplayer platform for GTA VI. Installs the newest release build (or the one you choose) from the ROME VI portal, and keeps the port, name, player slots and license key of the server's .toml files in step with the panel.",
    "features": None,
    "docker_images": {"Debian": "ghcr.io/parkervcp/yolks:debian"},
    "file_denylist": [],
    "startup": "./romevi-server serve",
    "config": {
        "files": json.dumps(CONFIG_FILES, indent=4),
        "startup": json.dumps({"done": "type help for commands, quit to stop"}, indent=4),
        "logs": "{}",
        "stop": "quit",
    },
    "scripts": {
        "installation": {
            "script": (HERE / "install.sh").read_text(encoding="utf-8"),
            "container": "ghcr.io/parkervcp/installers:debian",
            "entrypoint": "bash",
        },
    },
    "variables": [
        {
            "name": "Server name",
            "description": "The server's name on its console and on its page in the portal (name in server.toml). Players see the name set on the portal, not this one. Up to 64 characters, no quotes or backslashes.",
            "env_variable": "SERVER_NAME",
            "default_value": "My ROME VI server",
            "user_viewable": True,
            "user_editable": True,
            "rules": "required|string|max:64|regex:/^[^\"\\\\]+$/",
            "field_type": "text",
        },
        {
            "name": "Max players",
            "description": "How many players may be on at once (max_players in server.toml), 1 to 2048.",
            "env_variable": "MAX_PLAYERS",
            "default_value": "32",
            "user_viewable": True,
            "user_editable": True,
            "rules": "required|integer|between:1,2048",
            "field_type": "text",
        },
        {
            "name": "License key",
            "description": "The server's license key from the ROME VI portal (Servers > New server). Keep it secret: anyone who can see it can run a server under your name. Only people you give Startup access can see this field. The server does not start without a key.",
            "env_variable": "LICENSE_KEY",
            "default_value": "",
            "user_viewable": True,
            "user_editable": True,
            "rules": "nullable|string|max:200|regex:/^[A-Za-z0-9_-]+$/",
            "field_type": "text",
        },
        {
            "name": "Server build",
            "description": "Which server build the installer fetches: latest, or a build number such as 11. Used when the server is installed or reinstalled; changing it does not update a server that is already installed.",
            "env_variable": "VERSION",
            "default_value": "latest",
            "user_viewable": True,
            "user_editable": True,
            "rules": "required|string|max:10|regex:/^[a-z0-9]{1,10}$/",
            "field_type": "text",
        },
    ],
}

(HERE / "egg-romevi-server.json").write_text(
    json.dumps(egg, indent=4, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n"
)

text = (HERE / "egg-romevi-server.json").read_text(encoding="utf-8")
guide = GUIDE.read_text(encoding="utf-8")
GUIDE.write_text(
    GUIDE_BLOCK.sub(lambda _: "```json\n" + text.rstrip("\n") + "\n```", guide, count=1),
    encoding="utf-8",
    newline="\n",
)
