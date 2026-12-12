#!/usr/bin/env python3
"""Write ROME VI manifests for FiveM resources.

Give it one FiveM resource (a folder with fxmanifest.lua or __resource.lua) or a whole
resources folder (with [category] folders); it writes the same resources with a
manifest.lua, keeping the categories, into another folder. The input is never changed.

It does the mechanical part of a port and nothing else. Per resource it:

* writes manifest.lua, ROME VI's manifest, from fxmanifest.lua / __resource.lua: script
  lists with their wildcards expanded, the page (`ui_page`) and its files, dependencies
  (lowercased, FiveM server requirements dropped), and a small script for manifest
  `exports`;
* sets `legacy_client_scripts 'yes'` when the resource has client scripts, so it starts
  and runs them in players' games as FiveM does until it is ported;
* lists in `ui_sites` the sites on the web its page's HTML and CSS load from (a ROME VI
  page reaches no other);
* copies every file of the resource (the original manifest included, for reference);
* reports what the manifest had that ROME VI has no place for: streamed files, JavaScript
  and C# scripts, `@other/file` includes, escrow-encrypted files.

It does not read the scripts' code. Porting a resource to run on the server, the way
ROME VI resources are built, is docs/PORTING.md. Python 3.8+, standard library only. See
tools/README.md.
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
# Lua, as far as manifests need it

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
    page: str | None = None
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
        elif key == "ui_page":
            values = strings(entry.args)
            if not values:
                report.warn(f"{where}: `ui_page` has no file name; left out")
            elif "://" in values[0]:
                report.warn(
                    f"{where}: `ui_page` is {values[0]}: a page on the web cannot be a resource's page "
                    "on ROME VI; put the page's files in the resource and name its index.html"
                )
            elif page is not None:
                report.warn(f"{where}: `ui_page` is set twice; the first ({page}) was kept")
            else:
                page = values[0]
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

    if page is not None and page not in files:
        match = next((f for f in files if f.lower() == page.lower()), None)
        if match:
            report.warn(f"{manifest_file}: `ui_page` {page} is spelled {match!r} on disk; written as {match!r}")
            page = match
        else:
            report.warn(f"{manifest_file}: `ui_page` names {page}, which does not exist; left out")
            page = None

    final: dict[str, list[str]] = {}
    left_out: list[str] = []
    # What a page may load: its `files` as they are written, patterns included (the server
    # reads `ui/**/*`). Files of any kind are a page's; without a page only data is kept.
    page_files: list[str] = []
    for list_name in ("shared_scripts", "server_scripts", "client_scripts", "files"):
        out: list[str] = []
        for value, line in lists[list_name]:
            if list_name == "files" and page is not None:
                if value.startswith("@") or "***" in value or ".." in value.split("/"):
                    report.warn(f"{manifest_file} line {line}: `files` entry {value} is not one ROME VI reads; left out")
                elif "*" not in value and "?" not in value and value not in files:
                    match = next((f for f in files if f.lower() == value.lower()), None)
                    if match:
                        report.warn(f"{manifest_file} line {line}: `{value}` is spelled {match!r} on disk; written as {match!r}")
                        page_files.append(match)
                    else:
                        report.warn(f"{manifest_file} line {line}: `files` names {value}, which does not exist; left out")
                elif "?" in value:
                    # ROME VI's patterns have * and **; a ? is written out as the files it matches.
                    page_files.extend(f for f in files if glob_regex(value).match(f))
                elif value not in page_files:
                    page_files.append(value)
                continue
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
            f"`files`: {len(left_out)} file(s) were left out: without a `ui_page` a resource's files are "
            f"data for its scripts (.lua, .json, .txt), and ROME VI does not stream game assets: {shown}"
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
    if page is not None:
        final["files"] = [p for p in dict.fromkeys(page_files) if p not in client_side and p not in server]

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

    # A page's files have limits of their own, far larger; the server checks those.
    data = () if page is not None else ("files",)
    count = sum(len(final[k]) for k in ("shared_scripts", "server_scripts", "client_scripts") + data)
    if count > MAX_FILES:
        report.warn(f"it lists {count} files; a ROME VI resource can have at most {MAX_FILES}: merge some scripts")
    download = 0
    for list_name in ("shared_scripts", "client_scripts") + data:
        for path in final[list_name]:
            size = (source / path).stat().st_size if (source / path).exists() else len(report.extra_files.get(path, ""))
            download += size
            if size > MAX_FILE:
                report.warn(f"{path} is {size // 1024} KiB; ROME VI files can be at most 1024 KiB")
    for path in final["server_scripts"]:
        if (source / path).exists() and (source / path).stat().st_size > MAX_FILE:
            report.warn(f"{path} is {(source / path).stat().st_size // 1024} KiB; ROME VI files can be at most 1024 KiB")
    if download > MAX_DOWNLOAD:
        report.warn(f"its scripts and data are {download / MAX_FILE:.1f} MiB; all resources together can be at most 8 MiB")

    for list_name in ("shared_scripts", "server_scripts", "client_scripts"):
        for path in final[list_name]:
            if path in report.extra_files:
                continue
            with open(source / path, "rb") as script:
                head = script.read(64)
            if head.startswith(b"FXAP") or b"\x00" in head:
                report.warn(f"{path} is escrow-encrypted or binary; it cannot run on ROME VI")

    legacy = bool(final["client_scripts"])
    if legacy:
        count = len(final["client_scripts"])
        report.warn(
            f"it has {count} client script{'' if count == 1 else 's'}: the manifest sets "
            "`legacy_client_scripts 'yes'`, so they run in players' games as on FiveM (compatibility "
            "mode). ROME VI resources run on the server: port it with docs/PORTING.md, then remove the setting"
        )
    elif any(final[k] for k in ("shared_scripts", "server_scripts")):
        report.note(
            "its scripts are not read: if they use CfxLua syntax (`hash`, +=, ?.) or GTA V natives, "
            "the server names the file and line when the resource starts; docs/PORTING.md has the rest"
        )

    lines = [
        f"-- Converted from FiveM's {manifest_file} by tools/convert-fivem.py on {datetime.date.today().isoformat()}.",
        "-- Only the manifest was written; the scripts are as they were. Porting them: docs/PORTING.md.",
    ]
    for key, value in kept:
        lines.append(f"{key} {lua_string(value)}")
    if legacy:
        lines.append("")
        lines.append("-- Compatibility mode: the client scripts below run in players' games, as on FiveM.")
        lines.append("-- Remove this line once their logic has moved to the server scripts.")
        lines.append("legacy_client_scripts 'yes'")
    if page is not None:
        lines.append("")
        lines.append(f"ui_page {lua_string(page)}")
        sites = page_sites(source, files, report)
        if sites:
            lines.append("-- The sites on the web the page loads from (found in its HTML and CSS).")
            lines.append("ui_sites {")
            lines.extend(f"  {lua_string(site)}," for site in sites)
            lines.append("}")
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


# What a page's HTML loads (src and href, but not a link's) and its CSS (url(), @import).
LOADS = [
    re.compile(r"<(?!a[\s>])[a-z][^>]*?\b(?:src|href)\s*=\s*[\"']?((?:https?:)?//[^\"'\s>]+)", re.I | re.S),
    re.compile(r"url\(\s*[\"']?((?:https?:)?//[^\"')\s]+)", re.I),
    re.compile(r"@import\s+[\"']((?:https?:)?//[^\"']+)", re.I),
]
HOST = re.compile(r"^(?:(https?):)?//([a-z0-9-]+(?:\.[a-z0-9-]+)+)(?::(\d+))?(?:[/?#]|$)", re.I)


def page_sites(source: Path, files: list[str], report: "Report") -> list[str]:
    """The sites the page's HTML and CSS load from, as `ui_sites` entries."""
    sites: dict[str, str] = {}
    plain: set[str] = set()
    for path in files:
        if PurePosixPath(path).suffix.lower() not in (".html", ".htm", ".css"):
            continue
        try:
            text = (source / path).read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        for pattern in LOADS:
            for found in pattern.findall(text):
                match = HOST.match(found)
                if not match:
                    continue
                scheme, host, port = match.group(1), match.group(2).lower(), match.group(3)
                if host.split(".")[-1].isdigit() or host.endswith(("w3.org", ".localhost")):
                    continue
                site = f"https://{host}" + (f":{port}" if port and port != "443" else "")
                if scheme and scheme.lower() == "http":
                    plain.add(host)
                sites.setdefault(site, path)
    if plain:
        report.warn(
            f"its page loads from {', '.join(sorted(plain))} over http://; ROME VI pages reach "
            "sites over https only: `ui_sites` names them with https://, check they answer there"
        )
    if sites:
        report.note(
            f"its page loads from {len(sites)} site(s) on the web, listed in `ui_sites` (found in "
            "its HTML and CSS; its scripts may load from others): check each, or ship those files"
        )
    return sorted(sites)[:32]


def lua_string(value: str) -> str:
    return "'" + value.replace("\\", "\\\\").replace("'", "\\'").replace("\n", "\\n") + "'"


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


def default_output(source: Path) -> Path:
    """`romevi-converted` beside the input, and never inside a server's resources folder:
    the server would start the copies beside the originals. For an input inside one
    (`resources/[cars]/adder`), beside that resources folder."""
    source = source.resolve()
    beside = source.parent
    for ancestor in source.parents:
        if ancestor.name.lower() == "resources" or is_category(ancestor.name):
            beside = ancestor.parent
    return beside / "romevi-converted"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="convert-fivem.py",
        description="Write ROME VI manifests (manifest.lua) for FiveM resources (fxmanifest.lua). "
        "The mechanical part of a port: the scripts are copied as they are. docs/PORTING.md is the rest.",
    )
    parser.add_argument("input", type=Path, help="a FiveM resource folder, or a resources folder with [category] folders")
    parser.add_argument(
        "-o", "--output", type=Path,
        help="where to write the ROME VI resources (categories kept); default: romevi-converted beside the "
        "input, or beside the resources folder the input is in",
    )
    parser.add_argument("-n", "--dry-run", action="store_true", help="report and show the manifests; write nothing")
    parser.add_argument("--force", action="store_true", help="replace resources already in the output folder")
    parser.add_argument("-q", "--quiet", action="store_true", help="print only warnings and the summary")
    args = parser.parse_args(argv)

    source = args.input
    if not source.is_dir():
        print(f"error: {source} is not a folder", file=sys.stderr)
        return 1
    output = args.output or default_output(source)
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
        + ". Only manifests were written; the scripts are as they were. docs/PORTING.md shows how to port them."
    )
    text = "\n".join(lines + ["", summary]) + "\n"
    print(text, end="")
    if not args.dry_run and len(reports) > failed:
        (output / "conversion-report.txt").write_text(text, encoding="utf-8", newline="\n")
    return 2 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
