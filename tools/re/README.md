# Reading the previous framework

Scripts used to recover what the previous, source-less `leonida-client.dll` did. Their output is
decompiled code of that binary: keep it outside this repository (the scratchpad), and write down
only the game facts it shows, in `docs/GAME.md`.

Needs IDA Pro 9.1 with idalib and its Python environment.

```powershell
python dump.py <path>\leonida-client.dll <out>        # every function → <out>\funcs.c, index.json
python attribute.py <dll> <out>\funcs.c <out>\attribution.json   # functions → Rust source files
python show.py 0x1801a6cb0                            # one function, compact (run in <out>\..)
```
