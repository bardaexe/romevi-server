# The AMP template

`template/` is what CubeCoders' AMP needs to know the ROME VI server (its Generic module). Owners
read [the guide](../../docs/site/owners/amp.md); this page is for who changes or publishes it.
**Nobody has tried it in AMP yet.** Until somebody has, on Windows and on Linux,
`Meta.ConfigReleaseState` stays `EarlyWorkInProgress` and the guide says so at its top.

| File | What |
| --- | --- |
| `romevi-server.kvp` | The application: program, arguments, stop, console expressions |
| `romevi-serverconfig.json` | The settings AMP shows |
| `romevi-servermetaconfig.json` | Which files AMP writes them into |
| `romevi-serverports.json`, `romevi-serverupdates.json` | The ports; the steps of Update |
| `romevi-serveramp.toml` | `amp.toml`, the file the server is started with |
| `romevi-serverpublic.toml`, `romevi-serverdevelopment.toml` | The addresses of a server players join, and of a development server. `amp.toml` includes one of the two |
| `romevi-serverdownload.sh`, `romevi-serverdownload.ps1` | The install scripts |
| `manifest.json` | Our own template source; not part of a pull request to AMP's collection |

These files are under the MIT License, as AMP's own collection is.

    python tools/amp/check-template.py             the check; no AMP and no network, also in CI
    python tools/amp/check-template.py --online    which builds the portal offers the scripts
    python tools/amp/check-template.py --branch <folder>   a checkout of the branch is equal

## Publishing

Only on the owner's word: each step ends in something public. And only once a build newer than 15 is on the
release channel: build 15 knows no `[rcon]` table, so the install scripts refuse it. Owners add
`bardaexe/romevi-server:amp-templates`, a branch whose top folder holds exactly these files. It has no
workflow files, so a push to it starts none.

    git worktree add --detach <folder>
    git -C <folder> switch --orphan amp-templates        # later: git switch amp-templates
    python tools/amp/copy-template.py branch <folder>
    python tools/amp/check-template.py --branch <folder>
    git -C <folder> add -A
    git -C <folder> commit                               # [skip ci], "Patch notes: none"
    git -C <folder> push origin amp-templates            # the public step
    git worktree remove <folder>

A pull request to AMP's collection (`CubeCoders/AMPTemplates`) takes the files of
`python tools/amp/copy-template.py official <folder>`. CubeCoders asks that a person has tried them on
both systems first.
