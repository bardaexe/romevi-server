# Tools

## convert-fivem.py: a FiveM resource's manifest for ROME VI

`convert-fivem.py` does the mechanical part of porting a FiveM resource: it writes
`manifest.lua`. Give it one resource (a folder with `fxmanifest.lua` or `__resource.lua`)
or a whole resources folder; it writes the resources, `[category]` folders kept, into
another folder and never changes the input. Python 3.8 or newer, nothing to install.

It does not read or change the scripts. A ROME VI resource runs on the server only, so
porting one means moving its client scripts' logic to the server:
[docs/PORTING.md](../docs/PORTING.md) is the guide for that, for a person or an AI agent
(`tools/skills/port-fivem-resource` is the same as a Claude Code skill: copy the folder
into `.claude/skills/` of the folder you work in; the server package has it there
already).

```text
python tools/convert-fivem.py <resource or resources folder> [-o OUTPUT] [--dry-run] [--force] [--quiet]
```

| Option | What it does |
| --- | --- |
| `-o`, `--output` | Where the ROME VI resources go. Default: `romevi-converted` beside the input, and never inside a server's `resources` folder: for an input in one (`resources/[cars]/adder`), beside that `resources` folder. It cannot be the input, inside it, or around it. |
| `-n`, `--dry-run` | Report everything and print each `manifest.lua` it would write; write nothing. |
| `--force` | Replace resources already in the output folder (only those it converts). |
| `-q`, `--quiet` | Print only warnings and the summary. |

```powershell
# See what would happen to a whole FiveM resources folder
python tools/convert-fivem.py C:\fivem\resources --dry-run
# Write them beside it, in C:\fivem\romevi-converted
python tools/convert-fivem.py C:\fivem\resources
```

Look the result over before moving it into a server's `resources` folder: the server
starts whatever is there.

It prints a report (also saved as `conversion-report.txt` in the output folder). The exit
code is 0 when every manifest was written (warnings or not), 1 for bad arguments, and 2
when a resource could not be read (an unreadable manifest, or its folder already in the
output without `--force`).

### What it does

- **The manifest.** `fxmanifest.lua` / `__resource.lua` becomes `manifest.lua`:
  `client_script(s)`, `server_script(s)`, `shared_script(s)`, `file(s)` and
  `dependency`/`dependencies`, with wildcards (`client/*.lua`, `**/*.lua`) expanded to
  the files that exist, and a path whose case differs from the disk corrected.
  `fx_version`, `author`, `description`, `version`, `lua54` and `repository` are kept;
  `game(s)` and FiveM-only keys are left out.
- **The page.** `ui_page` and its `files` are kept as they are written, patterns
  included. The sites on the web its HTML and CSS load from (`<script src>`, stylesheets,
  `url()`, `@import`) are listed in `ui_sites`, as https: a ROME VI page reaches no other
  site. Its scripts are not read: check them for others.
- **Compatibility mode.** A resource with client scripts gets
  `legacy_client_scripts 'yes'`, so it starts and runs them in players' games as on FiveM
  until it is ported (the report says so for each). A resource without client scripts
  does not.
- **Names.** ROME VI resource names are lowercase letters, digits, `_` and `-`: a folder
  such as `PolyZone` is written as `polyzone`, and dependencies on it are changed to match.
- **Manifest exports.** `exports { 'getX' }` and `server_exports { ... }` become a small
  script (`romevi_exports_client.lua` / `romevi_exports_server.lua`) that registers each
  global function with `exports('getX', ...)`, so `exports.res:getX()` keeps working.
- **Built-in includes.** `@oxmysql/lib/MySQL.lua` (and mysql-async's, ghmattimysql's) are
  dropped: ROME VI has `MySQL.query`, `insert`, `scalar`, `update` and `transaction` built in.
- **Every file is copied**, including the original manifest and the files ROME VI cannot
  use, so nothing is lost.

### What it reports and leaves out of the manifest

- **Streamed assets.** `loadscreen`, `data_file`, `this_is_a_map`, and `files` that are
  neither a page's nor data (`.lua`, `.json`, `.txt`): ROME VI streams no game assets.
- **Other languages.** JavaScript (`.js`) and C# (`.dll`) scripts: ROME VI runs Lua only.
- **Other resources' files.** `@ox_lib/init.lua`-style includes: left out, with a
  `dependency` on that resource added; use its exports instead.
- **Escrow.** Resources with an `.fxap` file, or encrypted scripts, cannot be read or run
  outside FiveM.
- **Lua code in the manifest** (an `if`, a `local`): the line is skipped and reported.
- **Limits.** More than 63 script and data files, a file over 1 MiB, or more than 8 MiB
  of them are reported; the server would refuse them.

### What it leaves alone

The scripts. It does not read them, report on them or change them: whether a script works
is found by starting the resource (the console names the file and line) and by porting it
with the guide.

Tests: `python -m unittest discover -s tools -p "test_*.py"`.

## framework-re

Scripts used to study the previous, source-less client DLL; see docs/framework/README.md.
