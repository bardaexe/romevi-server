"""Tests for convert-fivem.py: python -m unittest discover -s tools -p "test_*.py" """

import contextlib
import importlib.util
import io
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("convert_fivem", HERE / "convert-fivem.py")
convert = importlib.util.module_from_spec(spec)
sys.modules["convert_fivem"] = convert  # dataclasses look their module up there
spec.loader.exec_module(convert)

CHAT_MANIFEST = """\
fx_version 'cerulean'
games { 'gta5', 'rdr3' }
author 'someone'
lua54 'yes'

--[[ a block
     comment ]]
ui_page 'html/index.html'
shared_script '@ox_lib/init.lua'
server_script '@oxmysql/lib/MySQL.lua'
client_scripts {
    'client/*.lua',
}
server_scripts { "server/main.lua" } -- trailing comment
files {
  'html/index.html',
  'html/app.js',
  'config.json',
}
dependencies { '/server:5848', '/onesync', 'PolyZone' }
data_file 'DLC_ITYP_REQUEST' 'stream/props.ytyp'
exports { 'getMessages' }
server_export 'sendMessage'
if GetConvar('x', '') == '' then end
"""


def write(root: Path, files: dict):
    for path, text in files.items():
        target = root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")


def run(*args) -> tuple[int, str]:
    out = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
        code = convert.main([str(a) for a in args])
    return code, out.getvalue()


class ManifestTests(unittest.TestCase):
    def test_entries_lists_chains_and_comments(self):
        entries, skipped = convert.parse_manifest(CHAT_MANIFEST)
        by_key = {e.key: e for e in entries}
        self.assertEqual(convert.strings(by_key["client_scripts"].args), ["client/*.lua"])
        self.assertEqual(convert.strings(by_key["server_scripts"].args), ["server/main.lua"])
        self.assertEqual(convert.strings(by_key["data_file"].args), ["DLC_ITYP_REQUEST", "stream/props.ytyp"])
        self.assertEqual(by_key["ui_page"].line, 8)
        self.assertEqual(skipped, [24], "the if statement is not a manifest entry")

    def test_long_strings_and_parenthesised_calls(self):
        entries, _ = convert.parse_manifest("description [[two\nlines]]\nclient_script('a.lua')\nfile 'b.json';")
        self.assertEqual([(e.key, convert.strings(e.args), e.line) for e in entries], [
            ("description", ["two\nlines"], 1),
            ("client_script", ["a.lua"], 3),
            ("file", ["b.json"], 4),
        ])

    def test_paths_and_names_follow_the_server(self):
        self.assertIsNone(convert.path_problem("client/main.lua"))
        self.assertIn("not a .lua", convert.path_problem("html/index.html"))
        self.assertIn("contains ' '", convert.path_problem("my file.lua"))
        self.assertEqual(convert.rome_name("PolyZone"), "polyzone")
        self.assertEqual(convert.rome_name("my.res"), "my_res")


class ConvertTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.resources = self.root / "resources"
        write(self.resources, {
            "[core]/chat/fxmanifest.lua": CHAT_MANIFEST,
            "[core]/chat/client/main.lua": "local x = 0\nx += 1\nlocal veh = GetVehiclePedIsIn(PlayerPedId(), false)\nSendNUIMessage({})\n",
            "[core]/chat/client/util.lua": "function Helper() return `WEAPON_PISTOL` end\nHelper()\n",
            "[core]/chat/server/main.lua": "function getMessages() return {} end\nfunction sendMessage() end\n"
                                           "RegisterCommand('say', function() end)\nMySQL.Async.fetchAll('SELECT 1', {})\n"
                                           "local p = vector3(1, 2, 3)\n",
            "[core]/chat/config.json": "{}",
            "[core]/chat/html/index.html": "<html></html>",
            "[core]/chat/html/app.js": "",
            "[gameplay]/[jobs]/PolyZone/__resource.lua": "client_script 'client.lua'\n",
            "[gameplay]/[jobs]/PolyZone/client.lua": "CreateThread(function() Wait(0) end)\n",
            "[gameplay]/notes/readme.txt": "not a resource",
        })
        self.output = self.root / "out"

    def tearDown(self):
        self.temp.cleanup()

    def test_a_resources_folder_converts_with_its_categories_and_reports_by_line(self):
        before = {p: p.read_bytes() for p in self.resources.rglob("*") if p.is_file()}
        code, report = run(self.resources, "-o", self.output)
        self.assertEqual(code, 0, report)
        chat = self.output / "[core]" / "chat"
        manifest = (chat / "manifest.lua").read_text(encoding="utf-8")
        self.assertIn("fx_version 'cerulean'", manifest)
        self.assertIn("client_scripts {\n  'client/main.lua',\n  'client/util.lua',\n  'romevi_exports_client.lua',\n}", manifest)
        self.assertIn("server_scripts {\n  'server/main.lua',\n  'romevi_exports_server.lua',\n}", manifest)
        self.assertIn("files {\n  'config.json',\n}", manifest)
        self.assertIn("dependencies {\n  'polyzone',\n  'ox_lib',\n}", manifest)
        self.assertNotIn("ui_page", manifest)
        self.assertNotIn("html/", manifest)
        self.assertIn("exports('getMessages', function(...) return getMessages(...) end)",
                      (chat / "romevi_exports_client.lua").read_text(encoding="utf-8"))
        self.assertTrue((chat / "html" / "index.html").exists(), "every file is copied")
        polyzone = self.output / "[gameplay]" / "[jobs]" / "polyzone" / "manifest.lua"
        self.assertIn("client_scripts {\n  'client.lua',\n}", polyzone.read_text(encoding="utf-8"))
        for expected in [
            "fxmanifest.lua line 8: `ui_page` was left out: ROME VI has no NUI",
            "fxmanifest.lua line 9: `@ox_lib/init.lua` loads another resource's file",
            "fxmanifest.lua line 20: dependency `PolyZone` is written as `polyzone`",
            "fxmanifest.lua line 21: `data_file` was left out",
            "fxmanifest.lua line 24: not a plain `key 'value'` entry",
            "2 file(s) players' games cannot be sent were left out",
            "client/main.lua line 2: `+=`-style assignment is CfxLua syntax",
            "client/main.lua line 3: GetVehiclePedIsIn is not something ROME VI provides on players' games",
            "client/main.lua line 4: SendNUIMessage is NUI",
            "client/util.lua line 1: `backtick` hashes are CfxLua syntax",
            "server/main.lua line 4: MySQL.Async is not in ROME VI's built-in MySQL",
            "server/main.lua line 5: vector3 is not something ROME VI provides on the server",
            "the folder is called 'PolyZone'",
            "skipped  [gameplay]",
        ]:
            self.assertIn(expected, report)
        self.assertNotIn("PlayerPedId is not", report)
        self.assertNotIn("Helper is not", report)
        self.assertNotIn("RegisterCommand is not", report)
        self.assertIn("note: fxmanifest.lua line 10: `@oxmysql/lib/MySQL.lua` left out: ROME VI has MySQL", report)
        self.assertTrue((self.output / "conversion-report.txt").exists())
        after = {p: p.read_bytes() for p in self.resources.rglob("*") if p.is_file()}
        self.assertEqual(before, after, "the input is never changed")
        # A second run does not replace what is there without --force.
        code, report = run(self.resources, "-o", self.output)
        self.assertEqual(code, 2)
        self.assertIn("already exists; pass --force", report)
        code, _ = run(self.resources, "-o", self.output, "--force")
        self.assertEqual(code, 0)

    def test_dry_run_writes_nothing_and_shows_the_manifest(self):
        code, report = run(self.resources / "[core]" / "chat", "-o", self.output, "--dry-run")
        self.assertEqual(code, 0, report)
        self.assertFalse(self.output.exists())
        self.assertIn("manifest.lua would be:", report)
        self.assertIn("    server_scripts {", report)

    def test_the_input_is_protected_and_bad_input_is_explained(self):
        code, report = run(self.resources, "-o", self.resources / "converted")
        self.assertEqual(code, 1)
        self.assertIn("must not be the input", report)
        code, report = run(self.resources / "[gameplay]" / "notes")
        self.assertEqual(code, 1)
        self.assertIn("no FiveM resources", report)

    def test_an_unreadable_manifest_fails_that_resource_only(self):
        write(self.resources, {"broken/fxmanifest.lua": "client_script 'a.lua\n"})
        code, report = run(self.resources, "-o", self.output)
        self.assertEqual(code, 2)
        self.assertIn("FAILED  broken", report)
        self.assertIn("fxmanifest.lua line 1: a quoted string is never closed", report)
        self.assertTrue((self.output / "[core]" / "chat" / "manifest.lua").exists())


if __name__ == "__main__":
    unittest.main()
