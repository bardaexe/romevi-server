#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Checks the AMP template in tools/amp/template/ against itself and against the server: the
files parse and name one another, every setting ends in a key the server knows, the license key
goes nowhere but into its one line, a development server stays on its machine, and the console's
expressions read the lines the server prints. Needs no AMP and no network.

    python tools/amp/check-template.py
    python tools/amp/check-template.py --online            also asks the portal what is offered
    python tools/amp/check-template.py --branch <folder>   also compares a published copy
"""
import ipaddress
import json
import re
import sys
import tomllib
import urllib.request
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
TEMPLATE = Path(__file__).resolve().parent / "template"
SOURCE = ROOT / "crates" / "romevi-server" / "src"
BASE = "https://raw.githubusercontent.com/bardaexe/romevi-server/amp-templates/"
SCRIPTS = {"Linux": "romevi-serverdownload.sh", "Windows": "romevi-serverdownload.ps1"}

APPLICATION = "romevi-server.kvp"
KVP_KEYS = """Meta.DisplayName Meta.Description Meta.OS Meta.Arch Meta.AarchSupport Meta.Author
Meta.URL Meta.DisplayImageSource Meta.ConfigManifest Meta.MetaConfigManifest Meta.ConfigRoot
Meta.MinAMPVersion Meta.SpecificDockerImage Meta.ContainerPolicy Meta.ConfigReleaseState
Meta.ConfigVersion Meta.AppConfigId App.DisplayName App.RootDir App.BaseDirectory
App.ExecutableWin App.ExecutableLinux App.CommandLineArgs App.EnvironmentVariables App.ExitMethod
App.ExitMethodWindows App.ExitString App.ExitTimeout App.HasWriteableConsole App.HasReadableConsole
App.ApplicationIPBinding App.Ports App.PrimaryApplicationPortRef App.MaxUsers App.AdminMethod
App.UpdateSources App.ApplicationReadyMode Console.AppReadyRegex Console.UserJoinRegex
Console.UserLeaveRegex Console.UserChatRegex Limits.SleepMode""".split()
SETTING_KEYS = ["DisplayName", "Category", "Subcategory", "Description", "Keywords", "FieldName",
                "InputType", "ParamFieldName", "DefaultValue", "EnumValues"]
INPUT_TYPES = ["text", "number", "Password", "checkbox", "enum", "hidden"]
STAGE_VARIABLES = {"$FullRootDir", "$FullBaseDir", "$FullInstanceDir"}

KEY_FIELD = "LicenseKey"
MODE_FIELD = "StartAs"
# Settings that go into no file of `amp.toml` and its two others.
NOT_IN_TEMPLATES = {KEY_FIELD, "ServerBuild", "Reinstall"}
# What AMP itself fills in for its own values.
AMP_VALUES = {"$ApplicationIPBinding": "0.0.0.0"}

INVENTED_KEY = "invented-key-for-this-check"
# Files of an owner, before and after AMP wrote the key; None: AMP must change nothing.
SECRETS = [
    ("other keys and comments",
     '# license_key = "old"\n[server]\n# license_key = "older"\nlicense_key = ""\n'
     '[rcon]\npassword = "a long password"\n[variables]\nweather_api_key = "w"\n',
     ('license_key = ""', f'license_key = "{INVENTED_KEY}"')),
    ("similar names",
     '[server]\nlicense_key = "old"\n[variables]\nlicense_key_old = "a"\nmy_license_key = "b"\n'
     'license_keys = "c"\nLicense_Key = "d"\nnote = "license_key = "\n',
     ('license_key = "old"', f'license_key = "{INVENTED_KEY}"')),
    ("a resource's own secret of that name, indented",
     '[variables]\n  license_key = "a resource\'s"\n[server]\nlicense_key = ""\n',
     ('\nlicense_key = ""', f'\nlicense_key = "{INVENTED_KEY}"')),
    ("line ends of Windows",
     '[server]\r\nlicense_key = "old"\r\n[database]\r\npassword = "p"\r\n',
     ('license_key = "old"', f'license_key = "{INVENTED_KEY}"')),
    ("a line the owner commented out", '[server]\n# license_key = "old"\n', None),
]

# Console lines, the source file each is from with words of it that must still stand there, and
# the player's number AMP must read: "join", "leave" or neither.
JOIN, LEAVE, NEITHER = "join", "leave", "neither"
JOINED = ("net/control/join.rs", "{} joined as player {} ({}/{capacity} players{signed_as})")
GONE = "world/departures.rs"
LOST = ("net/control/mod.rs", "lost the connection to {} and their launcher: the seat is free")
LINES = [
    ("player    ada joined as player 7 (3/32 players)", JOIN, "ada", "7", *JOINED),
    ("player    ada b joined as player 12 (1/32 players, portal account 44)", JOIN, "ada b", "12", *JOINED),
    ("player    left joined as player 7 (3/32 players)", JOIN, "left", "7", *JOINED),
    ("player    kicked joined as player 7 (3/32 players)", JOIN, "kicked", "7", *JOINED),
    ("player    ada (player 7) left the server", LEAVE, None, "7", GONE, "{who} left the server"),
    ("player    ada (player 7) left: they quit the game", LEAVE, None, "7", GONE, "{who} left: they quit the game"),
    ("player    ada (player 7) left for another server", LEAVE, None, "7", GONE, "{who} left for another server"),
    ("player    ada (player 7) left for single player", LEAVE, None, "7", GONE, "{who} left for single player"),
    ("player    ada (player 7) left: their launcher closed", LEAVE, None, "7", GONE, "{who} left: their launcher closed"),
    ("player    ada (player 7)'s game crashed", LEAVE, None, "7", GONE, "{who}'s game crashed"),
    ("player    ada (player 7)'s game crashed (exit code 0xC0000005) while still loading, after 42 s", LEAVE, None, "7",
     GONE, "{told} while still loading, after {}"),
    ("player    ada (player 7)'s game could not go on and closed", LEAVE, None, "7", GONE,
     "{who}'s game could not go on and closed"),
    ("player    ada (player 7) did not come back: the seat is free", LEAVE, None, "7", "world/rules/seats.rs",
     "{} (player {}) did not come back: the seat is free"),
    ("player    lost the connection to ada (player 7) and their launcher: the seat is free", LEAVE, None, "7", *LOST),
    ("player    ada did not reach free roam within 10 minutes: removed (player 7)", LEAVE, None, "7", "app/hub.rs",
     "{} did not reach free roam within {} minutes: removed (player {})"),
    ("admin     player 7 kicked by console · said (player 9) left", LEAVE, None, "7", "app/moderation.rs",
     "player {target} {what}{lasting} by {by}"),
    ("admin     player 7 banned for 2 days by console · cheating", LEAVE, None, "7", "app/moderation.rs", '"banned"'),
    ("player    player 9 (player 7) left the server", LEAVE, None, "7", GONE, "{who} left the server"),
    ("player    x (player 9) left (player 7) left the server", LEAVE, None, "7", GONE, "{who} left the server"),
    ("player    left (player 7) is loading the server's files", NEITHER, None, None, "app/comings.rs",
     "{who} is loading the server's files"),
    ("player    kicked is connecting: their game is starting", NEITHER, None, None, "app/comings.rs",
     "{name} is connecting: their game is starting"),
    ("player    ada left: they quit the game while it was starting, after 1 min 3 s", NEITHER, None, None,
     "app/comings.rs", "while it was starting, after"),
    ("script    ada (player 7) left the server", NEITHER, None, None, GONE, "{who} left the server"),
]
READY = ("server    ready · type help for commands, quit to stop", "bin/romevi-server/serve.rs",
         "ready · type help for commands, quit to stop")

problems = []


def expect(good, problem):
    if not good:
        problems.append(problem)


def read(name):
    return (TEMPLATE / name).read_text(encoding="utf-8")


def placeholders(text):
    return set(re.findall(r"\{\{(.+?)\}\}", text))


def is_uuid(text):
    try:
        return str(uuid.UUID(text)) == text
    except (ValueError, TypeError):
        return False


def python_regex(expression):
    """An expression of AMP's (.NET), compiled by Python."""
    return re.compile(re.sub(r"\(\?<(?![=!])", "(?P<", expression))


def load_objects(name):
    data = json.loads(read(name))
    expect(isinstance(data, list) and all(isinstance(entry, dict) for entry in data),
           f"{name} is not a list of objects")
    return data


def load_application():
    values = {}
    for number, line in enumerate(read(APPLICATION).splitlines(), 1):
        key, equals, value = line.partition("=")
        expect(equals and re.match(r"(Meta|App|Console|Limits)\.\w+$", key), f"{APPLICATION}:{number}: not Key=Value")
        expect(key not in values, f"{APPLICATION}: {key} is there twice")
        values[key] = value
    for key in KVP_KEYS:
        expect(key in values, f"{APPLICATION} lacks {key}")
        values.setdefault(key, "")
    return values


def check_files(app):
    manifest = json.loads(read("manifest.json"))
    for key in ("id", "authors", "origin", "url", "imagefile", "prefix", "repotype"):
        expect(key in manifest, f"manifest.json lacks {key}")
    expect(is_uuid(manifest.get("id")), "manifest.json: id is no UUID")
    expect(manifest.get("repotype") == "AppTemplates", "manifest.json: repotype is not AppTemplates")
    expect(is_uuid(app["Meta.AppConfigId"]), f"{APPLICATION}: Meta.AppConfigId is no UUID")
    named = [app["Meta.ConfigManifest"], app["Meta.MetaConfigManifest"], app["Meta.ConfigRoot"]]
    for key in ("App.Ports", "App.UpdateSources"):
        found = re.fullmatch(r"@IncludeJson\[(.+)\]", app[key])
        expect(found, f"{APPLICATION}: {key} includes no file")
        named += [found[1]] if found else []
    for name in named:
        expect((TEMPLATE / name).is_file(), f"{APPLICATION} names {name}, which is not there")
    for path in TEMPLATE.iterdir():
        expect(path.is_file(), f"{path.name}: AMP takes no folders")
        expect(path.name == "manifest.json" or re.fullmatch(r"romevi-server[a-z.0-9]*", path.name),
               f"{path.name}: names are lower-case and begin with romevi-server")
        if path.suffix != ".png":
            data = path.read_bytes()
            expect(b"\r" not in data.replace(b"\r\n", b"\n"), f"{path.name}: stray line ends")
            expect(not re.search(rb"romevi_sk_\w{6}|-----BEGIN", data), f"{path.name} holds something like a key")
    for name in SCRIPTS.values():
        expect(read(name).isascii(), f"{name}: Windows PowerShell and old shells read plain ASCII only")


def check_settings(settings):
    fields = [setting.get("FieldName") for setting in settings]
    expect(len(fields) == len(set(fields)), "a FieldName is there twice")
    for setting in settings:
        name = setting.get("FieldName")
        for key in SETTING_KEYS:
            expect(key in setting, f"setting {name} lacks {key}")
        expect(setting.get("InputType") in INPUT_TYPES, f"setting {name}: unknown InputType")
        expect(setting.get("IncludeInCommandLine") is False, f"setting {name} would be on the command line")
        if setting.get("InputType") == "checkbox":
            values = setting["EnumValues"]
            expect(set(values) == {"False", "True"}, f"setting {name}: a checkbox has False and True")
            expect(setting["DefaultValue"] in values.values(), f"setting {name}: the default is none of its values")
    return {setting["FieldName"]: setting for setting in settings}


def check_ports(ports, app):
    protocols = {port.get("Ref"): port.get("Protocol") for port in ports}
    expect(len(ports) == 2 and protocols == {"GamePort": "UDP", "RconPort": "TCP"}, "ports: not GamePort and RconPort")
    expect(app["App.PrimaryApplicationPortRef"] in protocols, "App.PrimaryApplicationPortRef is no port")
    starter = (ROOT / "server.example.toml").read_text(encoding="utf-8")
    known = {ref: re.search(rf'\[{table}\].*?\n#? ?listen = "127\.0\.0\.1:(\d+)"', starter, re.DOTALL)
             for ref, table in (("GamePort", "network"), ("RconPort", "rcon"))}
    for port in ports:
        found = known.get(port["Ref"])
        expect(found and int(found[1]) == port["Port"], f"port {port['Ref']} is not server.example.toml's")
        for path in TEMPLATE.iterdir():
            if path.suffix != ".png" and path.name != "romevi-serverports.json":
                expect(str(port["Port"]) not in path.read_text(encoding="utf-8"), f"{path.name} has a fixed port")


def check_stages(stages, settings):
    for stage in stages:
        name = stage.get("UpdateStageName")
        expect(name, "a stage has no name")
        expect(stage.get("UpdateSourcePlatform") in ("Windows", "Linux", "All"), f"stage {name}: unknown platform")
        expect(stage.get("SkipOnFailure") is False, f"stage {name} may fail unseen")
        used = placeholders(stage.get("UpdateSourceArgs", "") + stage.get("UpdateSourceTarget", ""))
        for unknown in used - STAGE_VARIABLES - set(settings):
            expect(False, f"stage {name}: {unknown} is no setting")
        if stage.get("UpdateSource") == "FetchURL":
            address = stage.get("UpdateSourceData", "")
            expect(address.startswith(BASE) and (TEMPLATE / address.removeprefix(BASE)).is_file(),
                   f"stage {name}: {address} is no file of ours")
        else:
            expect(stage.get("UpdateSource") == "Executable", f"stage {name}: unknown source")
    for platform, script in SCRIPTS.items():
        own = [stage for stage in stages if stage.get("UpdateSourcePlatform") == platform]
        kinds = [stage.get("UpdateSource") for stage in own]
        expect(kinds == ["FetchURL", "Executable"] and all(script in json.dumps(stage) for stage in own),
               f"{platform}: not one fetch of {script} and one run of it")
        text = read(script)
        expect(set(re.findall(r"https?://[\w.-]+", text)) == {"https://portal.romevi.net"},
               f"{script} names another address than the portal's")
        for wanted in ("/api/v1", "/downloads?channel=", "release"):
            expect(wanted in text, f"{script} lacks {wanted}")


def known_keys():
    """Every `table.key` of server.example.toml, those in comments too."""
    keys, table = set(), ""
    for line in (ROOT / "server.example.toml").read_text(encoding="utf-8").splitlines():
        if found := re.match(r"\[([\w.]+)\]", line):
            table = found[1]
        elif found := re.match(r"(?:# ?)?(\w+) = ", line):
            keys.add(f"{table}.{found[1]}")
    return keys


def check_templates(meta, stages, settings, ports):
    """AMP's three files, filled in as AMP does; gives what each says."""
    by_param = {setting["ParamFieldName"]: setting for setting in settings.values()}
    expect(len(by_param) == len(settings), "two settings have one ParamFieldName")
    values = {param: AMP_VALUES.get(setting["FieldName"], setting["DefaultValue"]) for param, setting in by_param.items()}
    values |= {port["Ref"]: str(port["Port"]) for port in ports}
    fetched = {stage["UpdateSourceArgs"]: stage["UpdateSourceData"].removeprefix(BASE)
               for stage in stages if stage.get("UpdateSourceTarget") == "{{$FullInstanceDir}}"}
    used, said, known = set(), {}, known_keys()
    for entry in (entry for entry in meta if entry.get("ConfigType") == "template"):
        file = entry["ConfigFile"]
        name = fetched.get(entry["ConfigFileTemplate"].removeprefix("./"))
        expect(name, f"{file}: no stage fetches its template")
        text = read(name) if name else ""
        used |= placeholders(text)
        for unknown in placeholders(text) - set(values):
            expect(False, f"{name}: no setting fills {unknown}")
        said[file] = tomllib.loads(re.sub(r"\{\{(.+?)\}\}", lambda found: values.get(found[1], ""), text))
        for table, keys in said[file].items():
            for key in keys if isinstance(keys, dict) else ():
                expect(f"{table}.{key}" in known, f"{name}: the server knows no {table}.{key}")
    expected = {param for param, setting in by_param.items() if setting["FieldName"] not in NOT_IN_TEMPLATES}
    expect(used == expected, f"settings that reach no file, or files' names without one: {used ^ expected}")
    return said


def check_modes(said, settings, app):
    """A development server is off by default, on this machine only, and every other one is not
    a development server."""
    started = re.fullmatch(r"serve --config (\S+)", app["App.CommandLineArgs"])
    expect(started and started[1] in said, "the server is not started with a file of AMP's")
    files = settings[MODE_FIELD]["EnumValues"]
    expect(settings[MODE_FIELD]["DefaultValue"] == files["False"], "Development server is not off by default")
    expect(said["amp.toml"]["include"] == ["server.toml", files["False"]], "amp.toml includes the wrong files")
    public, development = said.get(files["False"], {}), said.get(files["True"], {})
    expect(public.get("server", {}).get("development") is False, "a public server may be a development server")
    expect(development.get("server", {}).get("development") is True, "the development file switches nothing on")
    name = next(file for file in TEMPLATE.glob("*.toml") if "development = true" in file.read_text(encoding="utf-8"))
    for host in re.findall(r'listen = "(.+):\{\{\w+\}\}"', name.read_text(encoding="utf-8")) or ["none"]:
        # A fixed address: no setting and no address of the instance may open it.
        fixed = not placeholders(host)
        expect(fixed and ipaddress.ip_address(host).is_loopback, f"{name.name} listens on {host}")
    text = settings[MODE_FIELD]["Description"]
    for words in ("a public server needs a license key", "127.0.0.1", "never updates itself"):
        expect(words in text, f"the text of Development server does not say: {words}")


def write_key(text, rule, minds_headings):
    """What AMP's `ini` writer does with the license key, with its heading or without."""
    heading, key = "server", "license_key"
    pattern, table, lines = python_regex(rule["ConfigFormatRegex"]), "", []
    for line in text.split("\n"):
        if found := re.match(r"\[(.+)\]", line):
            table = found[1]
        found = pattern.match(line)
        if found and found["key"] == key and (table == heading or not minds_headings):
            end = "\r" if line.endswith("\r") else ""
            line = rule["ConfigFormat"].replace("{0}", key).replace("{1}", INVENTED_KEY) + end
        lines.append(line)
    return "\n".join(lines)


def check_license_key(meta, settings, stages, app):
    setting = settings[KEY_FIELD]
    expect(setting["InputType"] == "Password", "the license key is not masked")
    expect(setting["DefaultValue"] == "" and setting["ParamFieldName"] == "server.license_key",
           "the license key has a default or another place")
    # Nothing that ends on a command line, in the environment or in a log may name it.
    for place, text in (("a stage", json.dumps(stages)), (APPLICATION, json.dumps(app))):
        expect(KEY_FIELD not in text and "license_key" not in text, f"{place} names the license key")
    for path in TEMPLATE.glob("*.toml"):
        expect("license_key" not in path.read_text(encoding="utf-8"), f"{path.name} names the license key")
    rules = [entry for entry in meta if entry.get("ConfigType") != "template"]
    expect([rule.get("ConfigFile") for rule in rules] == ["secrets.toml"], "AMP edits another file than secrets.toml")
    rule = rules[0]
    pattern = python_regex(rule["ConfigFormatRegex"])
    starter = (ROOT / "secrets.example.toml").read_text(encoding="utf-8")
    hits = [line for line in starter.splitlines() if pattern.match(line)]
    expect(hits == ['license_key = ""'], f"secrets.example.toml: the rule finds {hits}")
    for name in ("server", "permissions", "mods"):
        path = ROOT / f"{name}.example.toml"
        if path.is_file():
            found = [line for line in path.read_text(encoding="utf-8").splitlines() if pattern.match(line)]
            expect(not found, f"{path.name}: the rule finds {found}")
    cases = [*SECRETS, ("the starter file", starter, ('\nlicense_key = ""', f'\nlicense_key = "{INVENTED_KEY}"'))]
    for name, before, change in cases:
        wanted = before.replace(*change) if change else before
        expect(change is None or before.count(change[0]) == 1, f"secrets, {name}: a bad case")
        for minds_headings in (True, False):
            after = write_key(before, rule, minds_headings)
            expect(after == wanted, f"secrets, {name}: another line than the license key changed")
            expect(change is None or after != wanted or tomllib.loads(after)["server"]["license_key"] == INVENTED_KEY,
                   f"secrets, {name}: the key is not where the server reads it")
    # A resource's secret of the same name, not indented: only the heading keeps it.
    text = '[server]\nlicense_key = ""\n[variables]\nlicense_key = "a resource\'s"\n'
    expect(tomllib.loads(write_key(text, rule, True))["variables"]["license_key"] == "a resource's",
           "secrets: a resource's own secret changed")


def check_console(app):
    texts = {name: app[f"Console.{name}Regex"] for name in ("AppReady", "UserJoin", "UserLeave", "UserChat")}
    for name, text in texts.items():
        expect(text.startswith("^") and text.endswith("$"), f"Console.{name}Regex does not match a whole line")
    ready, join, leave = (python_regex(texts[name]) for name in ("AppReady", "UserJoin", "UserLeave"))
    clock = "14:02:11  "
    line, source, words = READY
    expect(ready.match(clock + line), "the ready line is not found")
    expect(words in (SOURCE / source).read_text(encoding="utf-8"), f"{source} no longer says: {words}")
    for line, kind, name, number, source, words in LINES:
        expect(words in (SOURCE / source).read_text(encoding="utf-8"), f"{source} no longer says: {words}")
        joined, left = join.match(clock + line), leave.match(clock + line)
        expect(not ready.match(clock + line), f"read as ready: {line}")
        expect(bool(joined) == (kind == JOIN) and bool(left) == (kind == LEAVE), f"read wrongly, it is {kind}: {line}")
        if joined:
            expect((joined["username"], joined["userid"]) == (name, number), f"wrong player: {line}")
        if left:
            expect(left["userid"] == number, f"wrong player: {line}")


def ask_portal():
    with urllib.request.urlopen("https://portal.romevi.net/api/v1/downloads?channel=release", timeout=30) as answer:
        text = answer.read().decode("utf-8")
    listed = re.search(r"local release='(.+)'\n", read(SCRIPTS["Linux"]))[1]
    for platform in ("linux", "windows"):
        expression = listed.replace("'$CHANNEL'", "release").replace("'$PLATFORM'", platform)
        builds = [int(re.search(r'"version":"(\d+)"', found)[1]) for found in re.findall(expression, text)]
        expect(builds, f"the portal offers no build for {platform}")
        print(f"the portal offers for {platform}: build {max(builds, default='none')}")


def compare(folder):
    ours = {path.name: path.read_bytes().replace(b"\r\n", b"\n") for path in TEMPLATE.iterdir()}
    theirs = {path.name: path.read_bytes().replace(b"\r\n", b"\n") for path in folder.iterdir() if path.name != ".git"}
    for name in sorted(ours.keys() | theirs.keys()):
        expect(ours.get(name) == theirs.get(name), f"{folder.name}: {name} differs from tools/amp/template")


def main():
    app = load_application()
    settings_list = load_objects("romevi-serverconfig.json")
    meta = load_objects("romevi-servermetaconfig.json")
    ports = load_objects("romevi-serverports.json")
    stages = load_objects("romevi-serverupdates.json")
    check_files(app)
    settings = check_settings(settings_list)
    check_ports(ports, app)
    check_stages(stages, settings)
    said = check_templates(meta, stages, settings, ports)
    check_modes(said, settings, app)
    check_license_key(meta, settings, stages, app)
    check_console(app)
    arguments = sys.argv[1:]
    if "--online" in arguments:
        ask_portal()
    if "--branch" in arguments:
        compare(Path(arguments[arguments.index("--branch") + 1]))
    for problem in problems:
        print("romevi-server template:", problem)
    if problems:
        sys.exit(1)
    print(f"romevi-server template: ok ({len(settings)} settings, {len(ports)} ports, {len(stages)} stages)")


main()
