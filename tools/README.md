# Tools

## convert-fivem.py: FiveM resources to ROME VI resources

`convert-fivem.py` turns FiveM resources into ROME VI resources. Give it one resource (a
folder with `fxmanifest.lua` or `__resource.lua`) or a whole resources folder; it writes the
converted resources, `[category]` folders kept, into another folder and never changes the
input. Python 3.8 or newer, nothing to install.

```text
python tools/convert-fivem.py <resource or resources folder> [-o OUTPUT] [--dry-run] [--force] [--quiet]
```

| Option | What it does |
| --- | --- |
| `-o`, `--output` | Where the ROME VI resources go (default: `romevi-converted` beside the input). It cannot be the input, inside it, or around it. |
| `-n`, `--dry-run` | Report everything and print each `manifest.lua` it would write; write nothing. |
| `--force` | Replace resources already in the output folder (only those it converts). |
| `-q`, `--quiet` | Print only warnings and the summary. |

```powershell
# See what would happen to a whole FiveM resources folder
python tools/convert-fivem.py C:\fivem\resources --dry-run
# Convert it straight into a ROME VI server's resources folder
python tools/convert-fivem.py C:\fivem\resources -o C:\romevi-server\resources
```

It prints a report (also saved as `conversion-report.txt` in the output folder) with, for
each resource, every warning by file and line. The exit code is 0 when everything
converted (warnings or not), 1 for bad arguments, and 2 when a resource could not be
converted (an unreadable manifest, or its folder already in the output without `--force`).

### What it converts

- **The manifest.** `fxmanifest.lua` / `__resource.lua` becomes `manifest.lua`:
  `client_script(s)`, `server_script(s)`, `shared_script(s)`, `file(s)` and
  `dependency`/`dependencies`, with wildcards (`client/*.lua`, `**/*.lua`) expanded to
  the files that exist, and a path whose case differs from the disk corrected.
  `fx_version`, `author`, `description`, `version`, `lua54` and `repository` are kept;
  `game(s)` and FiveM-only keys are left out.
- **Names.** ROME VI resource names are lowercase letters, digits, `_` and `-`: a folder
  such as `PolyZone` is written as `polyzone`, and dependencies on it are changed to match.
- **Manifest exports.** `exports { 'getX' }` and `server_exports { ... }` become a small
  script (`romevi_exports_client.lua` / `romevi_exports_server.lua`) that registers each
  global function with `exports('getX', ...)`, so `exports.res:getX()` keeps working.
- **Built-in includes.** `@oxmysql/lib/MySQL.lua` (and mysql-async's, ghmattimysql's) are
  dropped: ROME VI has `MySQL.query`, `insert`, `scalar`, `update` and `transaction` built in.
- **Every file is copied**, including the original manifest and the files ROME VI cannot
  use, so nothing is lost.

### What it cannot convert (reported as warnings)

- **Game code.** ROME VI runs GTA VI, not GTA V. The scripts are scanned for calls ROME VI
  does not provide on that side (most FiveM functions and GTA V natives, `vector3`,
  `Citizen.InvokeNative`, `IsDuplicityVersion`...), each reported with its lines. Those
  scripts need rewriting against ROME VI's API (docs/HOSTING.md); the converter does not
  guess replacements.
- **Streamed assets.** `loadscreen`, `data_file`, `this_is_a_map` and `stream/` files:
  ROME VI has none of these, so they are left out of the manifest. (A resource's page,
  `ui_page` with its `files`, is supported: see "Pages over the game (NUI)" in
  `docs/HOSTING.md`.)
- **Other languages.** JavaScript (`.js`) and C# (`.dll`) scripts: ROME VI runs Lua only.
- **Other resources' files.** `@ox_lib/init.lua`-style includes: left out, with a
  `dependency` on that resource added; use its exports instead.
- **CfxLua syntax.** `` `backtick` `` hashes, `+=`-style assignment and `?.`: standard Lua
  5.4 cannot read them, so the file will not start until they are rewritten.
- **mysql-async and resource exports for MySQL.** `MySQL.Async.*`, `MySQL.Sync.*`,
  `MySQL.single`, `exports.oxmysql:...`: use the built-in `MySQL` functions; the database is
  SQLite, so check the SQL itself too.
- **Escrow.** Resources with an `.fxap` file, or encrypted scripts, cannot be read or run
  outside FiveM.
- **Lua code in the manifest** (an `if`, a `local`): the line is skipped and reported.
- **Limits.** More than 63 files, a file over 1 MiB, or more than 8 MiB for players to
  download are reported; the server would refuse them.

A conversion with no warnings still needs testing: start the resource on a server and read
what the console reports (it names the file and line of anything wrong).

Tests: `python -m unittest discover -s tools -p "test_*.py"`.

## framework-re

Scripts used to study the previous, source-less client DLL; see docs/framework/README.md.
