# Reading the previous framework

Scripts used to recover what the previous, source-less client DLL did. Their output is
decompiled code of that binary: keep it outside this repository (the scratchpad), and write down
only the game facts it shows, in `docs/GAME.md`.

Needs IDA Pro 9.1 with idalib and its Python environment.

```powershell
python dump.py <path>\romevi-client.dll <out>        # every function → <out>\funcs.c, index.json
python attribute.py <dll> <out>\funcs.c <out>\attribution.json   # functions → Rust source files
python show.py 0x1801a6cb0                            # one function, compact (run in <out>\..)
```

## ui

Node scripts that read the game's decoded script programs (kept outside this repository) for the
game's own UI: which program calls which native (`census.mjs`), the literal arguments passed to
some natives (`lit.mjs`) and the UI data model the programs describe (`types.mjs`). They print to
the screen and write only under `$ROMEVI_DUMPS/findings` (`D:/romevi-dumps/findings`); the facts
they showed are in `docs/design/GAME-UI.md`.
