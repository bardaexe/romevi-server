#!/usr/bin/env python3
"""Convert FiveM resources into ROME VI resources.

Give it one FiveM resource (a folder with fxmanifest.lua or __resource.lua) or a whole
resources folder (with [category] folders); it writes ROME VI resources, keeping the
categories, into another folder. The input is never changed.

What it does, per resource:

* writes manifest.lua, ROME VI's manifest, from fxmanifest.lua / __resource.lua: script
  lists with their wildcards expanded, files players' games can be sent, dependencies
  (lowercased, FiveM server requirements dropped), and a small script for manifest
  `exports`;
* copies every file of the resource (the original manifest included, for reference);
* reports, by file and line, what it could not convert: NUI pages, streamed files,
  JavaScript and C# scripts, `@other/file` includes, escrow-encrypted files, CfxLua-only
  syntax, and the functions the scripts call that ROME VI does not provide (most GTA V
  natives).

It converts a resource's structure and manifest. It does not port game code: a script
that drives GTA V natives needs rewriting against ROME VI's API. Python 3.8+, standard
library only. See tools/README.md.
"""

from __future__ import annotations

import argparse
import datetime
import os
import re
import shutil
import sys
from dataclasses import dataclass, field
from pathlib import Path, PurePosixPath

# ---------------------------------------------------------------------------------------------
# What ROME VI accepts (crates/romevi-session/src/resource.rs, romevi-script manifest.rs)

SENDABLE = (".lua", ".json", ".txt")
MAX_FILE = 1024 * 1024
MAX_DOWNLOAD = 8 * MAX_FILE
MAX_FILES = 63
FIVEM_MANIFESTS = ("fxmanifest.lua", "__resource.lua")
DEVICES = {"CON", "PRN", "AUX", "NUL"} | {f"{p}{n}" for p in ("COM", "LPT") for n in range(1, 10)}

LISTS = {
    "client_script": "client_scripts",
    "client_scripts": "client_scripts",
    "server_script": "server_scripts",
    "server_scripts": "server_scripts",
    "shared_script": "shared_scripts",
    "shared_scripts": "shared_scripts",
    "file": "files",
    "files": "files",
    "dependency": "dependencies",
    "dependencies": "dependencies",
}
# Kept as they are: ROME VI reads them and ignores them quietly.
KEPT = ("fx_version", "author", "description", "version", "lua54", "repository")
# Dropped without a word: they mean nothing here.
QUIET = {
    "name", "use_fxv2_oal", "use_experimental_fxv2_oal", "rdr3_warning", "node_version",
    "convar_category", "server_only", "clr_disable_task_scheduler", "disable_lazy_natives",
}
UNSUPPORTED = {
    "ui_page": "ROME VI has no NUI (HTML pages) yet; the page and its files were left out",
    "loadscreen": "ROME VI has no loading screens from resources",
    "loadscreen_manual_shutdown": "ROME VI has no loading screens from resources",
    "loadscreen_cursor": "ROME VI has no loading screens from resources",
    "data_file": "ROME VI does not stream game data files",
    "this_is_a_map": "ROME VI does not stream maps",
    "replace_level_meta": "ROME VI does not stream game data files",
    "before_level_meta": "ROME VI does not stream game data files",
    "after_level_meta": "ROME VI does not stream game data files",
    "provide": "a ROME VI resource cannot stand in for another; rename it, or change what depends on it",
    "provides": "a ROME VI resource cannot stand in for another; rename it, or change what depends on it",
    "escrow_ignore": "escrow (encrypted) resources cannot run on ROME VI",
    "dependency_escrow": "escrow (encrypted) resources cannot run on ROME VI",
}
EXPORT_KEYS = {"export": "client", "exports": "client", "server_export": "server", "server_exports": "server"}
# `@resource/file` includes ROME VI has built in.
BUILT_IN_INCLUDES = {
    "oxmysql/lib/mysql.lua": "ROME VI has MySQL.query/insert/scalar/update/transaction built in (SQLite)",
    "mysql-async/lib/mysql.lua": "ROME VI has MySQL.query/insert/scalar/update/transaction built in (SQLite)",
    "ghmattimysql/lib/mysql.lua": "ROME VI has MySQL.query/insert/scalar/update/transaction built in (SQLite)",
}

# Lua's own globals (the sandbox keeps table, string, math, utf8, coroutine and part of os).
LUA = {
    "assert", "error", "ipairs", "next", "pairs", "pcall", "print", "rawequal", "rawget",
    "rawlen", "rawset", "select", "setmetatable", "getmetatable", "tonumber", "tostring",
    "type", "xpcall", "table", "string", "math", "utf8", "coroutine", "os", "require",
    "unpack", "_G", "_VERSION", "json", "exports", "source",
}
# What ROME VI's resources get (crates/romevi-script/src/api.rs, scheduler.rs, presence.rs,
# crates/romevi-server/src/resources/storage.rs), by side.
COMMON = {
    "GetConvar", "GetConvarInt", "GetCurrentResourceName", "GetGameTimer", "AddEventHandler",
    "RegisterNetEvent", "TriggerEvent", "CreateThread", "SetTimeout", "Wait", "Citizen",
}
SERVER = COMMON | {
    "TriggerClientEvent", "GetPlayers", "GetPlayerName", "GetPlayerIdentifiers",
    "GetEntityCoords", "IsPlayerDead", "GetPlayerPed", "SetEntityCoords", "IsPlayerAdmin",
    "SpawnPlayer", "DespawnPlayer", "DropPlayer", "RegisterCommand", "ExecuteCommand",
    "IsPlayerAceAllowed", "IsPrincipalAceAllowed", "IsAceAllowed", "GetResourceKvp",
    "SetResourceKvp", "GetGameMode", "MySQL", "SetDiscordAppId", "SetRichPresence",
    "SetDiscordRichPresenceDetails", "SetDiscordRichPresenceAsset",
    "SetDiscordRichPresenceAssetText", "SetDiscordRichPresenceAssetSmall",
    "SetDiscordRichPresenceAssetSmallText", "SetDiscordRichPresenceAction",
    "ClearDiscordRichPresence",
}
CLIENT = COMMON | {
    "TriggerServerEvent", "ExecuteCommand", "AddBlipForCoord", "DoesBlipExist", "RemoveBlip",
    "SetBlipScale", "PlayerPedId", "GetEntityCoords",
}
CITIZEN = {"CreateThread", "Wait"}
# FiveM globals in lower case (CfxLua's runtime), which the scan would otherwise miss.
FIVEM_LOWERCASE = {"vector2", "vector3", "vector4", "vec2", "vec3", "vec4", "quat", "msgpack", "promise", "joaat"}
MYSQL = {"query", "insert", "scalar", "update", "transaction"}


def path_problem(path: str) -> str | None:
    """Why ROME VI refuses `path` as a resource file, or None (as check_path does)."""
    if len(path) > 192:
        return "is longer than 192 characters"
    for part in path.split("/"):
        if not part:
            return "has an empty folder name"
        if part in (".", ".."):
            return "uses . or .."
        bad = next((c for c in part if not (c.isascii() and (c.isalnum() or c in "._-"))), None)
        if bad is not None:
            return f"contains {bad!r}; ROME VI paths use letters, digits, . _ - and / only"
        if part.endswith("."):
            return "has a name ending in ."
    if not path.endswith(SENDABLE):
        return "is not a .lua, .json or .txt file"
    for part in path.split("/"):
        if part.split(".")[0].upper() in DEVICES:
            return "uses a Windows device name"
    return None


def name_problem(name: str) -> str | None:
    if not name:
        return "is empty"
    if len(name) > 64:
        return "is longer than 64 characters"
    if not all(c.isascii() and (c.islower() or c.isdigit() or c in "_-") for c in name):
        return "is not lowercase letters, digits, _ and - only"
    return None


def rome_name(name: str) -> str:
    """A FiveM resource name as ROME VI accepts it: lowercase letters, digits, _ and -."""
    lowered = "".join(c if c.isascii() and (c.isalnum() or c in "_-") else "_" for c in name.lower())
    return lowered[:64] or "resource"


def is_category(name: str) -> bool:
    return len(name) > 2 and name.startswith("[") and name.endswith("]")


# ---------------------------------------------------------------------------------------------
# Lua, as far as manifests and a scan of scripts need it

class LuaError(Exception):
    def __init__(self, line: int, message: str):
        super().__init__(f"line {line}: {message}")
        self.line = line
        self.message = message


@dataclass
class Token:
    kind: str  # name, str, num, op, backtick
    value: str
    line: int
    spaced: bool = True  # whitespace before it


LONG_OPEN = re.compile(r"\[(=*)\[")
OPERATORS = sorted(
    ["...", "..=", "<<=", ">>=", "//=", "..", "==", "~=", "<=", ">=", "<<", ">>", "//", "::",
     "+=", "-=", "*=", "/=", "%=", "^=", "|=", "&=", "?."],
    key=len, reverse=True,
)
ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "a": "\a", "b": "\b", "f": "\f", "v": "\v",
           "\\": "\\", '"': '"', "'": "'", "\n": "\n"}


def lex(text: str) -> list[Token]:
    tokens: list[Token] = []
    i, line, n = 0, 1, len(text)
    spaced = True
    while i < n:
        c = text[i]
        if c == "\n":
            line, i, spaced = line + 1, i + 1, True
            continue
        if c in " \t\r\f\v":
            i, spaced = i + 1, True
            continue
        start_line = line
        if text.startswith("--", i):
            m = LONG_OPEN.match(text, i + 2)
            if m:
                close = "]" + m.group(1) + "]"
                j = text.find(close, m.end())
                if j < 0:
                    raise LuaError(line, "a --[[ comment is never closed")
                line += text.count("\n", i, j)
                i, spaced = j + len(close), True
                continue
            j = text.find("\n", i)
            i, spaced = (n if j < 0 else j), True
            continue
        if c in "\"'":
            j, out = i + 1, []
            while True:
                if j >= n or text[j] == "\n":
                    raise LuaError(start_line, "a quoted string is never closed")
                ch = text[j]
                if ch == "\\":
                    nxt = text[j + 1:j + 2]
                    if nxt in ESCAPES:
                        out.append(ESCAPES[nxt])
                        line += nxt == "\n"
                        j += 2
                    elif nxt == "z":
                        j += 2
                        while j < n and text[j] in " \t\r\n":
                            line += text[j] == "\n"
                            j += 1
                    elif nxt.isdigit():
                        m = re.match(r"\d{1,3}", text[j + 1:])
                        out.append(chr(int(m.group(0)) % 256))
                        j += 1 + len(m.group(0))
                    else:
                        out.append(nxt)
                        j += 2
                elif ch == c:
                    break
                else:
                    out.append(ch)
                    j += 1
            tokens.append(Token("str", "".join(out), start_line, spaced))
            i, spaced = j + 1, False
            continue
        if c == "[":
            m = LONG_OPEN.match(text, i)
            if m:
                close = "]" + m.group(1) + "]"
                j = text.find(close, m.end())
                if j < 0:
                    raise LuaError(line, "a [[ string is never closed")
                body = text[m.end():j]
                if body.startswith("\n"):
                    body = body[1:]
                line += text.count("\n", i, j)
                tokens.append(Token("str", body, start_line, spaced))
                i, spaced = j + len(close), False
                continue
        if c == "`":
            j = text.find("`", i + 1)
            if j < 0 or "\n" in text[i:j]:
                raise LuaError(line, "a `backtick` string is never closed")
            tokens.append(Token("backtick", text[i + 1:j], line, spaced))
            i, spaced = j + 1, False
            continue
        if c.isalpha() or c == "_":
            m = re.compile(r"[A-Za-z_][A-Za-z0-9_]*").match(text, i)
            tokens.append(Token("name", m.group(0), line, spaced))
            i, spaced = m.end(), False
            continue
        if c.isdigit() or (c == "." and text[i + 1:i + 2].isdigit()):
            m = re.compile(r"0[xX][0-9a-fA-F.]+(?:[pP][+-]?\d+)?|[0-9.]+(?:[eE][+-]?\d+)?").match(text, i)
            tokens.append(Token("num", m.group(0), line, spaced))
            i, spaced = m.end(), False
            continue
        op = next((o for o in OPERATORS if text.startswith(o, i)), c)
        tokens.append(Token("op", op, line, spaced))
        i, spaced = i + len(op), False
    return tokens


@dataclass
class Entry:
    key: str
    args: list  # str, or list of str / (key, value) pairs
    line: int


def parse_manifest(text: str) -> tuple[list[Entry], list[int]]:
    """The manifest's `key value` statements, and the lines it could not read as one."""
    tokens = lex(text)
    entries: list[Entry] = []
    skipped: list[int] = []

    def opens(tok: Token | None) -> bool:
        return tok is not None and (tok.kind == "str" or (tok.kind == "op" and tok.value in "{("))

    def value(i: int):
        tok = tokens[i]
        if tok.kind == "str":
            return tok.value, i + 1
        if tok.kind == "op" and tok.value == "{":
            items, i = [], i + 1
            while i < len(tokens) and not (tokens[i].kind == "op" and tokens[i].value == "}"):
                tok = tokens[i]
                if tok.kind == "op" and tok.value in ",;":
                    i += 1
                elif tok.kind == "name" and i + 1 < len(tokens) and tokens[i + 1].value == "=":
                    inner, i = value(i + 2)
                    items.append((tok.value, inner))
                elif tok.kind == "op" and tok.value == "[":
                    raise LuaError(tok.line, "keyed table")
                else:
                    inner, i = value(i)
                    items.append(inner)
            if i >= len(tokens):
                raise LuaError(tokens[-1].line, "a { list is never closed")
            return items, i + 1
        if tok.kind in ("num", "name") and tok.value not in ("function", "local", "if", "for", "while", "return", "end"):
            return tok.value, i + 1
        raise LuaError(tok.line, "not a simple value")

    i = 0
    while i < len(tokens):
        tok = tokens[i]
        nxt = tokens[i + 1] if i + 1 < len(tokens) else None
        if tok.kind == "name" and opens(nxt):
            key, line, args, j = tok.value, tok.line, [], i + 1
            try:
                while j < len(tokens) and opens(tokens[j]):
                    if tokens[j].kind == "op" and tokens[j].value == "(":
                        j += 1
                        while j < len(tokens) and tokens[j].value != ")":
                            if tokens[j].value == ",":
                                j += 1
                                continue
                            arg, j = value(j)
                            args.append(arg)
                        j += 1
                    else:
                        arg, j = value(j)
                        args.append(arg)
                entries.append(Entry(key, args, line))
                i = j
                if i < len(tokens) and tokens[i].value == ";":
                    i += 1
                continue
            except LuaError:
                pass
        skipped.append(tok.line)
        this = tok.line
        while i < len(tokens) and tokens[i].line == this:
            i += 1
    return entries, sorted(set(skipped))


def strings(args: list) -> list[str]:
    """Every plain string among a manifest entry's arguments."""
    out = []
    for arg in args:
        if isinstance(arg, str):
            out.append(arg)
        elif isinstance(arg, list):
            out.extend(strings([a for a in arg if not isinstance(a, tuple)]))
    return out


# ---------------------------------------------------------------------------------------------
# Converting one resource

@dataclass
class Report:
    name: str
    source: Path
    target: Path
    warnings: list[str] = field(default_factory=list)
    notes: list[str] = field(default_factory=list)
    manifest: str = ""
    extra_files: dict = field(default_factory=dict)  # path -> text written beside the scripts
    failed: str | None = None

    def warn(self, message: str):
        self.warnings.append(message)

    def note(self, message: str):
        self.notes.append(message)


def glob_regex(pattern: str) -> re.Pattern:
    out, i = [], 0
    while i < len(pattern):
        if pattern.startswith("**/", i):
            out.append("(?:.*/)?")
            i += 3
        elif pattern.startswith("**", i):
            out.append(".*")
            i += 2
        elif pattern[i] == "*":
            out.append("[^/]*")
            i += 1
        elif pattern[i] == "?":
            out.append("[^/]")
            i += 1
        else:
            out.append(re.escape(pattern[i]))
            i += 1
    return re.compile("".join(out) + r"\Z")


def resource_files(folder: Path) -> list[str]:
    files = []
    for path in sorted(folder.rglob("*")):
        if path.is_file() and ".git" not in path.relative_to(folder).parts:
            files.append(path.relative_to(folder).as_posix())
    return files


def convert_resource(source: Path, target: Path, manifest_file: str) -> Report:
    name = rome_name(source.name)
    report = Report(name, source, target)
    if name != source.name:
        report.warn(
            f"the folder is called {source.name!r}; ROME VI names are lowercase letters, digits, "
            f"_ and -, so it is written as {name!r} (resources that depend on it are changed to match)"
        )
    text = (source / manifest_file).read_text(encoding="utf-8", errors="replace")
    try:
        entries, skipped = parse_manifest(text)
    except LuaError as error:
        report.failed = f"{manifest_file} line {error.line}: {error.message}; fix it and convert again"
        return report
    for line in skipped:
        report.warn(
            f"{manifest_file} line {line}: not a plain `key 'value'` entry (Lua code?); skipped: "
            "copy what it does into manifest.lua by hand"
        )
    files = resource_files(source)
    if any(f.endswith(".fxap") for f in files) or (source / ".fxap").exists():
        report.warn(
            "this resource is escrow-encrypted (it has an .fxap file): its encrypted scripts cannot "
            "be read or run outside FiveM; ask its author for the source"
        )
    lists: dict[str, list[tuple[str, int]]] = {k: [] for k in ("shared_scripts", "server_scripts", "client_scripts", "files", "dependencies")}
    kept: list[tuple[str, str]] = []
    exports: dict[str, list[str]] = {"client": [], "server": []}
    for entry in entries:
        key, where = entry.key, f"{manifest_file} line {entry.line}"
        if key in LISTS:
            for value in strings(entry.args):
                lists[LISTS[key]].append((value, entry.line))
            if any(isinstance(a, list) and any(isinstance(x, tuple) for x in a) for a in entry.args):
                report.warn(f"{where}: `{key}` has keyed entries (key = value); they were skipped")
        elif key in KEPT:
            values = strings(entry.args)
            if values:
                kept.append((key, values[0]))
        elif key in ("game", "games"):
            games = [g for g in strings(entry.args)]
            report.note(
                f"{where}: written for {', '.join(games) or 'a game'} on FiveM; ROME VI runs GTA VI, "
                "so game natives, models, coordinates and hashes in the scripts will not match"
            )
        elif key in QUIET:
            pass
        elif key in UNSUPPORTED:
            report.warn(f"{where}: `{key}` was left out: {UNSUPPORTED[key]}")
        elif key in EXPORT_KEYS:
            exports[EXPORT_KEYS[key]].extend(strings(entry.args))
        else:
            report.warn(f"{where}: unknown key `{key}`; left out")

    def expand(list_name: str, value: str, line: int) -> list[str]:
        where = f"{manifest_file} line {line}"
        if value.startswith("@"):
            other, _, inner = value[1:].partition("/")
            built_in = BUILT_IN_INCLUDES.get(f"{other}/{inner}".lower())
            if built_in:
                report.note(f"{where}: `{value}` left out: {built_in}")
                return []
            dependency = rome_name(other)
            report.warn(
                f"{where}: `{value}` loads another resource's file, which ROME VI cannot; it was left "
                f"out and `dependency '{dependency}'` added: use that resource's exports instead "
                f"(or copy the file into this resource)"
            )
            if dependency not in [d for d, _ in lists["dependencies"]]:
                lists["dependencies"].append((dependency, line))
            return []
        if "*" in value or "?" in value:
            pattern = glob_regex(value)
            found = [f for f in files if pattern.match(f)]
            if not found:
                report.warn(f"{where}: `{value}` matches no file; left out")
            return found
        if value not in files:
            # FiveM finds files whatever their case on Windows; ROME VI's paths are exact.
            match = next((f for f in files if f.lower() == value.lower()), None)
            if match:
                report.warn(f"{where}: `{value}` is spelled {match!r} on disk; written as {match!r}")
                return [match]
            report.warn(f"{where}: `{list_name}` names {value}, which does not exist; left out")
            return []
        return [value]

    final: dict[str, list[str]] = {}
    left_out: list[str] = []
    for list_name in ("shared_scripts", "server_scripts", "client_scripts", "files"):
        out: list[str] = []
        for value, line in lists[list_name]:
            for path in expand(list_name, value, line):
                where = f"{manifest_file} line {line}"
                if list_name != "files" and not path.endswith(".lua"):
                    kind = {".js": "JavaScript", ".dll": "C#", ".ts": "TypeScript"}.get(PurePosixPath(path).suffix, "non-Lua")
                    report.warn(f"{where}: {path} is a {kind} script; ROME VI runs Lua only, so it was left out")
                    continue
                problem = path_problem(path)
                if problem and list_name == "files" and not path.endswith(SENDABLE):
                    left_out.append(path)
                    continue
                if problem:
                    report.warn(f"{where}: {path} {problem}; left out (rename it and add it by hand)")
                    continue
                if path in FIVEM_MANIFESTS or path == "manifest.lua":
                    continue
                if path not in out:
                    out.append(path)
        final[list_name] = out
    if left_out:
        shown = ", ".join(left_out[:6]) + (f" and {len(left_out) - 6} more" if len(left_out) > 6 else "")
        report.warn(
            f"`files`: {len(left_out)} file(s) players' games cannot be sent were left out "
            f"(ROME VI sends only .lua, .json and .txt; no NUI or streamed assets): {shown}"
        )
    server = set(final["server_scripts"])
    for list_name in ("shared_scripts", "client_scripts", "files"):
        both = [p for p in final[list_name] if p in server]
        if both:
            report.warn(
                f"{', '.join(both)} is both a server script and in `{list_name}`; ROME VI never sends "
                f"server scripts to players, so it was kept as a server script only"
            )
            final[list_name] = [p for p in final[list_name] if p not in server]
    client_side = set(final["shared_scripts"]) | set(final["client_scripts"])
    final["files"] = [p for p in final["files"] if p not in client_side]

    dependencies: list[str] = []
    for value, line in lists["dependencies"]:
        where = f"{manifest_file} line {line}"
        if value.startswith("/"):
            report.note(f"{where}: dependency `{value}` is a FiveM server requirement; left out")
            continue
        dependency = rome_name(value)
        if dependency != value:
            report.warn(f"{where}: dependency `{value}` is written as `{dependency}` (ROME VI names are lowercase)")
        if dependency not in dependencies and dependency != name:
            dependencies.append(dependency)

    for side, names in exports.items():
        if not names:
            continue
        shim = f"romevi_exports_{side}.lua"
        body = [
            "-- Made by tools/convert-fivem.py. FiveM's manifest declared these exports; ROME VI",
            "-- registers exports from scripts, so this calls the global functions of the same name.",
        ]
        for export in names:
            if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", export):
                body.append(f"exports('{export}', function(...) return {export}(...) end)")
            else:
                report.warn(f"manifest export `{export}` is not a Lua name; left out")
        report.extra_files[shim] = "\n".join(body) + "\n"
        final["client_scripts" if side == "client" else "server_scripts"].append(shim)
        report.note(f"manifest exports ({side}) are registered by {shim}")

    count = sum(len(final[k]) for k in ("shared_scripts", "server_scripts", "client_scripts", "files"))
    if count > MAX_FILES:
        report.warn(f"it lists {count} files; a ROME VI resource can have at most {MAX_FILES}: merge some scripts")
    download = 0
    for list_name in ("shared_scripts", "client_scripts", "files"):
        for path in final[list_name]:
            size = (source / path).stat().st_size if (source / path).exists() else len(report.extra_files.get(path, ""))
            download += size
            if size > MAX_FILE:
                report.warn(f"{path} is {size // 1024} KiB; ROME VI files can be at most 1024 KiB")
    for path in final["server_scripts"]:
        if (source / path).exists() and (source / path).stat().st_size > MAX_FILE:
            report.warn(f"{path} is {(source / path).stat().st_size // 1024} KiB; ROME VI files can be at most 1024 KiB")
    if download > MAX_DOWNLOAD:
        report.warn(f"players would download {download / MAX_FILE:.1f} MiB of it; all resources together can be at most 8 MiB")

    # Scan what will run for what ROME VI does not have.
    defined = set()
    sources: dict[str, str] = {}
    for list_name in ("shared_scripts", "server_scripts", "client_scripts"):
        for path in final[list_name]:
            if path in report.extra_files:
                continue
            raw = (source / path).read_bytes()
            if raw.startswith(b"FXAP") or b"\x00" in raw[:64]:
                report.warn(f"{path} is escrow-encrypted or binary; it cannot run on ROME VI")
                continue
            sources[path] = raw.decode("utf-8", errors="replace")
            defined |= definitions(sources[path])
    for list_name, known in (("shared_scripts", SERVER | CLIENT), ("server_scripts", SERVER), ("client_scripts", CLIENT)):
        side = {"shared_scripts": "either side", "server_scripts": "the server", "client_scripts": "players' games"}[list_name]
        for path in final[list_name]:
            if path in sources:
                for message in scan(sources[path], known | defined, side):
                    report.warn(f"{path} {message}")

    lines = [
        f"-- Converted from FiveM's {manifest_file} by tools/convert-fivem.py on {datetime.date.today().isoformat()}.",
        "-- It converts structure, not game code: read the conversion report for what to check.",
    ]
    for key, value in kept:
        lines.append(f"{key} {lua_string(value)}")
    for list_name in ("shared_scripts", "server_scripts", "client_scripts", "files"):
        if final[list_name]:
            lines.append("")
            lines.append(f"{list_name} {{")
            lines.extend(f"  {lua_string(p)}," for p in final[list_name])
            lines.append("}")
    if dependencies:
        lines.append("")
        lines.append("dependencies {")
        lines.extend(f"  {lua_string(d)}," for d in dependencies)
        lines.append("}")
    report.manifest = "\n".join(lines) + "\n"
    if not any(final[k] for k in ("shared_scripts", "server_scripts", "client_scripts")):
        report.warn("it has no Lua scripts left to run")
    return report


def lua_string(value: str) -> str:
    return "'" + value.replace("\\", "\\\\").replace("'", "\\'").replace("\n", "\\n") + "'"


def definitions(text: str) -> set[str]:
    """Global names a script defines (functions and assignments), so calls to them are fine."""
    found = set(re.findall(r"\bfunction\s+([A-Za-z_][A-Za-z0-9_]*)\s*[(.:]", text))
    found |= set(re.findall(r"(?m)^\s*(?:local\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*=(?!=)", text))
    found |= set(re.findall(r"\blocal\s+function\s+([A-Za-z_][A-Za-z0-9_]*)", text))
    found |= set(re.findall(r"\blocal\s+([A-Za-z_][A-Za-z0-9_]*)", text))
    return found


def scan(text: str, known: set[str], side: str) -> list[str]:
    """What a script uses that ROME VI's Lua does not have, by line."""
    try:
        tokens = lex(text)
    except LuaError as error:
        return [f"line {error.line}: {error.message}; the rest of the file was not checked"]
    found: dict[str, list[int]] = {}
    messages: list[str] = []

    def add(key: str, line: int):
        found.setdefault(key, []).append(line)

    for i, tok in enumerate(tokens):
        prev = tokens[i - 1] if i else None
        nxt = tokens[i + 1] if i + 1 < len(tokens) else None
        if tok.kind == "backtick":
            add("backtick", tok.line)
        elif tok.kind == "op" and tok.value in ("+=", "-=", "*=", "/=", "%=", "^=", "..=", "|=", "&=", "<<=", ">>=", "//="):
            add("compound", tok.line)
        elif tok.kind == "op" and tok.value == "?.":
            add("safe", tok.line)
        elif tok.kind == "name":
            after_dot = prev is not None and prev.kind == "op" and prev.value in (".", ":")
            if prev is not None and prev.kind == "name" and prev.value == "function":
                continue
            calls = nxt is not None and (nxt.kind == "str" or (nxt.kind == "op" and nxt.value in "({"))
            if tok.value == "Citizen" and nxt is not None and nxt.value == "." and i + 2 < len(tokens):
                member = tokens[i + 2].value
                if member not in CITIZEN:
                    add(f"Citizen.{member}", tok.line)
                continue
            if tok.value == "MySQL" and nxt is not None and nxt.value == "." and i + 2 < len(tokens):
                member = tokens[i + 2].value
                if member not in MYSQL:
                    add(f"MySQL.{member}", tok.line)
                continue
            if tok.value == "exports" and nxt is not None and i + 2 < len(tokens):
                target = tokens[i + 2]
                if (nxt.value == "." and target.value in ("oxmysql", "ghmattimysql", "mysql-async")) or (
                    nxt.value == "[" and target.kind == "str" and target.value in ("oxmysql", "ghmattimysql", "mysql-async")
                ):
                    add("exports.mysql", tok.line)
                continue
            if after_dot or not calls or tok.value in known or tok.value in LUA:
                continue
            if tok.value[0].isupper() or tok.value in FIVEM_LOWERCASE:
                add(tok.value, tok.line)

    def lines(numbers: list[int]) -> str:
        unique = sorted(set(numbers))
        shown = ", ".join(str(n) for n in unique[:5]) + (f" (and {len(unique) - 5} more)" if len(unique) > 5 else "")
        return ("line " if len(unique) == 1 else "lines ") + shown

    for key, numbers in found.items():
        at = lines(numbers)
        if key == "backtick":
            messages.append(f"{at}: `backtick` hashes are CfxLua syntax; standard Lua 5.4 cannot read the file: write the hash as a number")
        elif key == "compound":
            messages.append(f"{at}: `+=`-style assignment is CfxLua syntax; standard Lua 5.4 cannot read the file: write x = x + 1")
        elif key == "safe":
            messages.append(f"{at}: `?.` is CfxLua syntax; standard Lua 5.4 cannot read the file")
        elif key == "Citizen.InvokeNative":
            messages.append(f"{at}: Citizen.InvokeNative calls GTA V natives by hash; ROME VI cannot")
        elif key.startswith("Citizen."):
            messages.append(f"{at}: {key} is not in ROME VI (Citizen has CreateThread and Wait)")
        elif key.startswith("MySQL."):
            messages.append(
                f"{at}: {key} is not in ROME VI's built-in MySQL (query, insert, scalar, update, "
                "transaction, each with .await; SQLite underneath, so check the SQL too)"
            )
        elif key == "exports.mysql":
            messages.append(f"{at}: calls a MySQL resource's exports; use ROME VI's built-in MySQL.query and the like")
        elif key in ("SendNUIMessage", "SendNuiMessage", "RegisterNUICallback", "RegisterNuiCallbackType", "SetNuiFocus"):
            messages.append(f"{at}: {key} is NUI, which ROME VI does not have yet")
        else:
            messages.append(f"{at}: {key} is not something ROME VI provides on {side} (a FiveM function or GTA V native?)")
    return messages


# ---------------------------------------------------------------------------------------------
# Finding resources and writing them

def manifest_of(folder: Path) -> str | None:
    for name in FIVEM_MANIFESTS:
        if (folder / name).is_file():
            return name
    return None


def find_resources(root: Path, relative: Path = Path(), depth: int = 0, skipped: list | None = None):
    """(folder, path relative to the resources folder, manifest file) for every resource."""
    skipped = [] if skipped is None else skipped
    for entry in sorted(root.iterdir()):
        if not entry.is_dir() or entry.name.startswith("."):
            continue
        manifest = manifest_of(entry)
        if manifest:
            yield entry, relative / entry.name, manifest
        elif is_category(entry.name) and depth < 8:
            yield from find_resources(entry, relative / entry.name, depth + 1, skipped)
        else:
            skipped.append(relative / entry.name)


def inside(path: Path, folder: Path) -> bool:
    try:
        path.resolve().relative_to(folder.resolve())
        return True
    except ValueError:
        return False


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="convert-fivem.py",
        description="Convert FiveM resources (fxmanifest.lua) into ROME VI resources (manifest.lua). "
        "Converts structure and manifest, not game code; reports what it could not convert.",
    )
    parser.add_argument("input", type=Path, help="a FiveM resource folder, or a resources folder with [category] folders")
    parser.add_argument(
        "-o", "--output", type=Path,
        help="where to write the ROME VI resources (categories kept); default: romevi-converted beside the input",
    )
    parser.add_argument("-n", "--dry-run", action="store_true", help="report and show the manifests; write nothing")
    parser.add_argument("--force", action="store_true", help="replace resources already in the output folder")
    parser.add_argument("-q", "--quiet", action="store_true", help="print only warnings and the summary")
    args = parser.parse_args(argv)

    source = args.input
    if not source.is_dir():
        print(f"error: {source} is not a folder", file=sys.stderr)
        return 1
    output = args.output or source.resolve().parent / "romevi-converted"
    if inside(output, source) or inside(source, output):
        print(
            f"error: the output folder ({output}) must not be the input ({source}), inside it, or around it; "
            "the input is never changed",
            file=sys.stderr,
        )
        return 1
    manifest = manifest_of(source)
    skipped: list[Path] = []
    if manifest:
        found = [(source, Path(rome_name(source.name)), manifest)]
    else:
        found = list(find_resources(source, skipped=skipped))
    if not found:
        print(
            f"error: no FiveM resources in {source}: a resource has fxmanifest.lua or __resource.lua, "
            "and categories are folders in [brackets]",
            file=sys.stderr,
        )
        return 1

    reports: list[Report] = []
    names: dict[str, Path] = {}
    for folder, relative, manifest_file in found:
        target = output / relative.parent / rome_name(folder.name)
        report = convert_resource(folder, target, manifest_file)
        if report.name in names:
            report.failed = f"another resource is also called {report.name} ({names[report.name]}); rename one"
        names.setdefault(report.name, folder)
        if not report.failed and target.exists() and not args.force:
            report.failed = f"{target} already exists; pass --force to replace it"
        reports.append(report)

    if not args.dry_run:
        for report in reports:
            if report.failed:
                continue
            if report.target.exists():
                shutil.rmtree(report.target)
            shutil.copytree(report.source, report.target, ignore=shutil.ignore_patterns(".git"))
            (report.target / "manifest.lua").write_text(report.manifest, encoding="utf-8", newline="\n")
            for path, text in report.extra_files.items():
                (report.target / path).write_text(text, encoding="utf-8", newline="\n")

    lines = []
    for report in reports:
        title = f"{report.name}  ({report.source} -> {report.target})"
        if report.failed:
            lines.append(f"FAILED  {title}\n  {report.failed}")
            continue
        state = "converted with warnings" if report.warnings else "converted"
        lines.append(f"{state}  {title}")
        lines.extend(f"  warning: {w}" for w in report.warnings)
        if not args.quiet:
            lines.extend(f"  note: {n}" for n in report.notes)
            if args.dry_run:
                lines.append("  manifest.lua would be:")
                lines.extend(f"    {l}" for l in report.manifest.splitlines())
    for path in skipped:
        lines.append(f"skipped  {path}: no fxmanifest.lua or __resource.lua, and not a [category]")
    failed = sum(1 for r in reports if r.failed)
    warned = sum(1 for r in reports if r.warnings and not r.failed)
    summary = (
        f"{len(reports) - failed} of {len(reports)} resource(s) {'would be ' if args.dry_run else ''}converted"
        f" ({warned} with warnings, {failed} failed)"
        + ("" if args.dry_run else f" into {output}")
        + ". This converts structure and manifests, not game code: check every warning, and test each resource."
    )
    text = "\n".join(lines + ["", summary]) + "\n"
    print(text, end="")
    if not args.dry_run and len(reports) > failed:
        (output / "conversion-report.txt").write_text(text, encoding="utf-8", newline="\n")
    return 2 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
