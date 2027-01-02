# Architecture: how the code is laid out, and the rules that keep it so

This is the rule contributors read before they add a file, a module or a crate. The checks named
here run on every pull request (`.github/workflows/checks.yml`) and locally with the same commands.

## Principles

1. **A folder is one subject, a file is one job, a function is one step.**
2. **Data flows down, effects come back up as values.** The world's rules take what happened and
   the time, and return decisions. They never lock, send, log to a player, or read the clock
   themselves.
3. **One definition of each thing.** A setting, a console command, an order to a game, a hook:
   declared once, as data, and read by the code, the console, the reference and the docs.
4. **Names say the subject.** "nui" is a resource's page. "gameui" is the game's own interactions,
   menus and notices. "ui" alone is not used for a module name.
5. **Ported GPL files are not reshaped.** They stay where `scripts/license-map.toml` puts them,
   whole, so they can still be compared with their sources.

## Crates

| Crate | One job | May use (workspace crates) |
|---|---|---|
| `romevi-abi` | The runtime's contract with the client DLL, and the table of the other game runtimes ROME VI can be a mod in (`runtimes`) | none |
| `romevi-mod` | `romevi.dll` (GPL): the one file in another runtime's mods folder, which installs ROME VI from the portal, and finds, checks and loads the framework | `romevi-abi` |
| `romevi-guard-api` | The interface to the separate anti-cheat: the facts it is told, its replies, the messages with its process and with a player's PC and the questions a game answers there, its C functions, and the stub in its place | none |
| `romevi-quic` | QUIC transport, and (with its `server` feature) the sealed tunnel of an owner's relay | none |
| `romevi-relay` | The relay an owner hosts (`romevi-relay` program): the players' port, the link to its game server, the flow table; the link's server side and the secret, which the server uses | `romevi-quic` |
| `romevi-session` | The protocol as plain types and codecs. No sockets, no threads, no statics | none |
| `romevi-natives` | The natives table (`data/natives.tsv`), name search, argument checks, call layout; which arguments are whole numbers (`data/plain-numbers.tsv`, written by `tools/natives/plain_numbers.py`); which kind of item each of the game's unlock ids is (`data/unlock-kinds.bin`, `unlocks`) | `romevi-session` (the wire form of an entity or player argument, `native_args`) |
| `romevi-link` | The protocol over QUIC: the game's connection, push stream, files stream, inspect, the in-memory pipe, the headless player (`headless/`: route, path, pilot, bot) | `romevi-session`, `romevi-quic` |
| `romevi-voice` | Proximity voice | `romevi-session` (the `VOICE` datagram lane) |
| `romevi-mods` | Server mods: what a package holds by its bytes (`judge/`), which of its files are loaded, the list told to launchers, the block list. The launcher carries `judge/` too | `romevi-session` (the kinds of the game's files) |
| `romevi-prompts` | Key prompts (GPL) | none |
| `romevi-game` | Knowledge of the game build | `romevi-abi` |
| `romevi-nui` | The page host and what the game shares with it; `media/`: H.264 by Windows' decoder, Motion JPEG by our own (`media/jpeg/`), the Ogg demuxer's fix | `romevi-session` |
| `romevi-pluto` | Pluto, built from source (`pluto/`, vendored unmodified; `patches/` is applied to a copy when building), and the calls mlua has no name for | none |
| `romevi-script` | The script runtime (Pluto) and the API's classes | `romevi-session`, `romevi-natives`, `romevi-pluto` |
| `romevi-script-loader` | Loads the Lua DLL | `romevi-session` |
| `romevi-script-plugin` | The Lua DLL | `romevi-script`, `romevi-session`, `romevi-natives` |
| `romevi-client` | The in-game framework | abi, game, prompts, natives, session, link, nui, script-loader, voice, mods, guard-api |
| `romevi-server` | The dedicated server | natives, session, link, quic, relay, mods, script, voice, guard-api |
| `romevi-api` | The reference | server, relay, script, session, natives |

The release workflows of this repo and of the runtime repo build by crate name and output path:
`romevi-client` (`romevi_client.dll`), `romevi-script-plugin` (`romevi_script_plugin.dll`),
`romevi-nui` (`romevi-nui.exe`, features `media` and `engine`), `romevi-mod` (`romevi.dll`),
`romevi-server`. These names, the
DLLs' exported functions and the `repr(C)` layouts that cross a DLL or process boundary do not
change; tests pin them. The page host depends on `romevi-session` alone, so a build cache keyed on
`crates/romevi-nui/**` and `crates/romevi-session/**` is complete. That is why `romevi-session`
uses no other crate of ours: `romevi-natives` and `romevi-link` use it, not the other way round,
and the page host has no QUIC, rustls or aws-lc in its build.

## romevi-server

```
src/
  lib.rs              the module list and the public names
  bin/romevi-server/  main.rs, cli.rs, serve.rs, shutdown.rs (closing the server,
                      once, and starting it again), closing.rs (what asks it to stop from
                      outside: its window, the end of the Windows session, signals), keys.rs, inspect.rs, updates.rs, development.rs
                      (a server started with development_mode), bot.rs (the bot command)
  log.rs, log/        what the server says: heard.rs (what one thread says while a command runs,
                      kept for its answer), kept.rs (the last lines, for who follows the log)
  config/             server.toml: registry.rs (what a command, a setting and its Place are,
                      the Registry), keys.rs (the file's keys that are no settings), files.rs
                      (includes, secrets.toml), document.rs (one file parsed, with places),
                      walk.rs, own.rs and permissions.rs (tables and keys against the registry),
                      typed.rs (TOML values to a setting's text and back), statement.rs (what
                      the files say, one thing at a time), values.rs (what a start keeps),
                      problems.rs
  store/              what is on disk: accounts, bans, names, world, scripts, audit.rs (who did
                      what on the console from elsewhere), resources'
                      files and recordings of players (the money store
                      stays in app/money: it keeps world::money's types, and store may not
                      use world). Read and changed in memory; writer.rs puts it on the disk
                      behind, for profile_file.rs (redb) and world_file.rs (SQLite)
    database/         the resources' tables: pool.rs (a thread for each connection, jobs and
                      tickets), one link each for sqlite, mysql and postgres, tables.rs (one
                      description for all), bulk.rs (whole tables), mover.rs (from SQLite)
    backups/          copies of all of it: archive.rs (the zip), local.rs (files), remote/
                      (tables of a database server), restore.rs (at a start)
  world/              the rules. Pure: no locks, threads, clocks, sockets
    mod.rs            World: the one owner of everything below
    decisions.rs      what a rule returns: orders to games, notices for hooks, removals
    happening.rs      what happened to an entity, and how it is told
    roster.rs         players and the world side of a seat
    rules/            the World methods, one file a feature: seats, fights, aim, blasts/,
                      vehicles/, peds, objects, streets, buckets, happenings, sight,
                      fastenings
    sync.rs           a game's sync taken: motion, reports, what the view is made of
    motion.rs  routing.rs  features.rs  service.rs
    entities/  views/  fights/ (aim.rs: what resources hear of shots and aim)  blasts/
    vehicles/  peds/  objects/  streets/  buckets/
    gameui/  money/  looks/ (who each player is drawn as, and the spawn hold)
    screens/          the game models' screens players use (`screen.used`): checked, their
                      hooks, a transfer refused while one is open (the host's book keeps it)
    marks/            resources' blips and markers: who sees which, who is inside a marker
                      (pure; the host's `resources/marks.rs` and `host/marks.rs` carry it out)
    particles/        resources' particle effects: the games near a one-shot, which game runs
                      which loop (pure; the host's `resources/particles.rs` and
                      `host/particles.rs` carry it out)
    sight/            what a player can see: occluder boxes and the baked occlusion map
                      (`map.rs`, a ray through it `march.rs`, the shared cache of rays round
                      a pair `cells.rs`) in their scene, resources' marks (always shown,
                      shown to, sees all), each viewer's pairs and their verdicts, the cover
                      checks' rays, what is heard (`loud.rs`), who came into each player's
                      view and who left it (`watch.rs`, for the resources' sight hooks);
                      views leave out what it hides (`views/seeing.rs`), `views/grid.rs` finds the players near a viewer,
                      `views/scope.rs` cuts the looks to what each game shows, and
                      `rules/sight.rs` is its rules (boxes, marks, hit and blast cover)
    fastenings/       players resources fastened to a player or an entity: the table, the
                      cycle and depth checks, the orders (`rules/fastenings.rs` checks and ends)
  identity/           who may join and act: auth, tickets, tokens, launcher, moderation,
                      permissions, arrivals.rs (players connecting while resources hold
                      them: pure, the cap and the clock given), rcon_password.rs (the
                      password's rules and proofs), attempts.rs (wrong ones counted, pure)
  guard/              the anti-cheat's side here: host.rs (its process, started again when it
                      ends) and library.rs (that process: `guard-host`), feed.rs (what it is
                      told, a bounded queue), samples.rs, orders.rs, functions.rs, holds.rs
                      (what goes on for a player, exemptions), flags.rs (the flags' rules, pure),
                      settings.rs; `app/guard/` ties it to the hub, `store/flags.rs` keeps it
  portal/             the license lease, the server list, profile calls, the published
                      occlusion map (`occlusion.rs`; `app/occlusion.rs` loads a map at start)
  panel/              the panel on the portal: orders and the rights they need (`order.rs`), the
                      link that asks the portal for them (`link.rs`), and what they may do to the
                      server's folder: files with their history, secrets, templates, the kept
                      log. The keeper (`bin/romevi-server/keeper.rs`) uses it while the server is
                      down; `app/panel/` ties it to the hub (players, resources, power, figures)
  update/             newer server builds: the portal's newest, checked, staged in
                      `updates/` beside the program and put in place at the next start
  resources/          the script host: service.rs (the thread), host/, catalog, entry,
                      recordings/ (the recordings of players under way, shared with net),
                      api/ (one file per class, named as the class), hooks.rs, listing.rs
                      (what it publishes for the console), push_queue.rs (what waits for
                      each push stream, bounded; `net/push.rs` writes it), figures.rs (what each
                      resource costs, pure), profiling.rs and host/profiling.rs (recordings of
                      their functions; `app/profiling.rs` is what the console and the panel ask)
  net/                connections and streams: accept, connection, control/ (join.rs,
                      held.rs: a join waiting for the resources, its HELD lines), push,
                      files, capture (the recordings' parts), datagrams, voice, discovery,
                      load, reach and owner_relay (their settings; `owner_relay` is the owner's relays, apart from
                      voice's relay)
  console/            editor, completion, painting, commands/, operate.rs (the one way to use the
                      console from elsewhere: a line in, its answer out, and the resources, the
                      status and the log for tools). RCON, players in the game
                      (`resources/host/operators.rs`) and the portal's panel all go through it;
                      `app/operators.rs` keeps the password and who signed in
  rcon/               the port for tools: listen.rs (who may connect, and how many), tls.rs,
                      session.rs (one tool: its sign-in and its requests), messages.rs
  app/                the composition root: server.rs, hub.rs (what every thread shares),
                      dispatch.rs (carries decisions out), lobby.rs (a seat's connection side),
                      sync.rs (a sync answered, its view made), questions.rs (what goes
                      through the resources' thread first), entities.rs (the script API's
                      calls of the rules), settings.rs (the convars the rules are given),
                      buckets.rs (bucket 0's sky), money/ (the balances' database),
                      arrivals.rs (the arrivals' desk: what each waiting join is told),
                      reach.rs (the home network, UPnP, STUN and punches), owner_relay/ (each
                      relay's link thread and what the hub keeps of it),
                      update.rs (the updater's worker), restart.rs (the program started again
                      on `restart_server`), tests/ (the server's tests of the rules over loopback)
  reference.rs        typed tables for romevi-api
```

A world rule is called the same way everywhere:

```rust
let decisions = hub.world(|world| world.something(args, now));
hub.dispatch(decisions);
```

A setting is declared by the module that owns it as a `config::Setting` value (the world's
parts, listed once in `world/settings.rs`; voice; resources' recordings; the license lease;
the log's level in
`config/registry.rs`), and `app/registry.rs` names each module's list once. A command is one
`config::Command` in the table of its group under `console/commands/`. `console::REGISTRY` puts
the tables, the settings and the file's other keys (`config::KEYS`) in the one `config::Registry`;
the reader of server.toml is given it (so `config` knows no feature), and
the console's `set`, `exec` and completion, `Server.GetSetting` (from `world::SETTINGS`) and the
reference read it.

### Layers (lowest first; a module may use only the ones named)

| Module | May use |
|---|---|
| `log` | nothing |
| `config` | `log` |
| `store` | `log`, `config` |
| `world` | `log`, `config` |
| `identity` | `log`, `config`, `store` |
| `portal` | `log`, `config`, `identity` |
| `update` | `log`, `config` |
| `resources` | `log`, `config`, `store`, `world`, `identity` |
| `net` | `log`, `config`, `world`, `identity`, `resources::service` |
| `app` | everything above |
| `console` | `log`, `config`, `app` |
| `reference`, `bin` | everything |

Inside `world`: `decisions`, `routing`, `motion` and `sight` use none of the others; `fights`
uses `decisions`; `entities` uses `routing` and `fights`; `happening` and `views` use `entities`
(`views` and `roster` also use `sight`); the
features (`vehicles`, `peds`, `objects`, `streets`, `blasts`, `gameui`, `money`, `buckets`) use
those and never each other (`roster` uses `fights` too, for a player's standing); `sync`,
`mod.rs` and `rules/` (the `World` methods, one file per feature) use all of them. No file under `world/` names
`Mutex`, `RwLock`, `thread`, `mpsc`, `Instant::now`, `SystemTime::now`, `crate::net`, `crate::app`
or `crate::resources`: time is an argument, which also keeps the tests free of real time.

### Threads

| Thread | Its work |
|---|---|
| `romevi-quic` | The socket: reads every packet and finds whose it is; takes in new connections; relays' frames |
| `romevi-lane-<n>` | The connections that came in: their packets opened and sealed, their timers, and what the games send as datagrams (syncs and their views, body poses, speech). One less than the processors, at least one (`app/threads.rs`), each serving its own connections; the lowest at work first, one more before those are busy or when packets had to wait, the players shared evenly among them (`romevi-quic`'s `endpoint/balance.rs`), the others asleep |
| `romevi-stream` | One conversation each: a game's requests, downloads, a launcher's lease. A push stream is written by its connection's lane (`net/push.rs`, `romevi_quic::Feed`) |
| `romevi-resources` | Every resource's scripts, one piece at a time |

What holds between them (for a connection's packets, [TRANSPORT.md](TRANSPORT.md)):

- **One connection's datagrams are handled in the order they came, by one lane at a time**, also
  while the connection is given to another lane. Between two connections there is no order.
- **A lane takes the world's lock once per turn** for all the syncs waiting in it: each is taken
  (its number, its lease, its state, in one hold), then what the views are made of is read. All
  poses of a view are from that one moment and none is newer than the view's time. The views
  are made after the lock is let go.
- **Of several syncs of one player waiting in a turn each is taken, and the newest answered.**
- **What syncs decided is carried out in the order it was decided under the lock**
  (`app/turnstile.rs`), so orders reach a game's push stream in that order. What other threads
  decide is in that order only when it goes through `Hub::in_turn`, as the street events do: their
  round is a lane's, and their starts and ends come from streams and scripts. Never call it from
  within `hub.dispatch`, which may hold a turn already.
- **The street events' round is made once in a lane's turn**, when it is due, after the turn's syncs
  were taken. While the events are off and every game knows it, it looks at nobody.
- **Speech is routed by a picture of where everyone is** (`net/voice/whereabouts.rs`), at most a
  tenth of a second old, and made anew at once when someone joins, leaves, comes back or changes
  routing bucket. What players and resources decide about voice (mutes, channels, who may be
  recorded and on which connection) is never in it: it is read for every frame under the relay's
  lock, the one it is written under, so a "no" counts for every frame after it. A recording
  played to players (`net/voice/playing.rs`) is routed by the same picture.
- **A viewer belongs to a connection.** A seat taken back starts with a new one, so that a view
  still being made for the old connection cannot touch it; whom its player saw is carried over for
  the resources' sight hooks until the first new view.
- **When something came is read at the socket** and judges a sync's pace and how far its player
  went; how long it waited for a lane does not count.

### Locks

The world and its seats sit under one lock, taken only through `hub.world`. While it is held a
thread may take a seat's viewer lock (a sync makes its view under the viewer's own lock after the
world's is let go), the seats' links', the launchers' or the removals' lock, and read the convars
or the permissions; never the other way round. The push streams' lock is never taken under the
world's: `hub.dispatch` runs after it is let go. A connection's lock (in `romevi-quic`) may be taken
under any of the server's: nothing under it calls the server.

## romevi-client

```
src/
  lib.rs
  attach/       the four `extern "C"` entry points, setup, tick, lost (a script thread the game
                ended: started again, or the session ends)
  selfhost/     the framework in another game runtime, as a mod
  platform/     settings.rs (every environment read), storage, log, fatal, launcher, session
                (what the frame and the session thread share), telemetry (the records),
                phone_screen and model_screen (what the drawing, the world and the pages share
                about the game's own screens),
                target (the server the game is for, replaced by a switch), recycle,
                recorder/ (the flight recorder: ring.rs pure, file.rs the CSV)
  frame/        schedule.rs (the per-frame order, in one place), free_roam, probe, telemetry,
                join_hold/, switch/ (switching servers in place)
  game/         calls.rs (the `Game` facade), local, census, making (an entity made step by step),
                motion (put or walked after a pose), ped_flags (the flags that hold a ped to a walk),
                settling (when a newly bound ped's health may first be written)
  natives/      natives the server runs in this game (their queue and trace; running one is
                game/natives/)
  world/        the shared world in this game: mod.rs (orders, requests, clear, moved),
                registry.rs (server id to game handle, for every kind), spawn/, look/, others/,
                vehicles/ (with looks.rs: resources' vehicle looks), peds/, objects/, streets/,
                places/, indoors, marks/ (blips and markers), particles/ (resources' particle
                effects), money/
                (the server's money in the game's own, and the game's own changes reported),
                interiors, map_parts, map_props (the map's own props near a place, for
                `MapProp.FindNear`), scenery/ (the game's own world as resources change it),
                model_screens/ (the game's script render targets matched to DUIs claimed for
                models: `follow.rs` plain state, `used.rs` a visit to a used screen, `game.rs`
                the game behind a trait),
                roll/ (GPL: the combat roll),
                condition/ (the local player's invincible and frozen state),
                occlusion_bake/ (a developer switch: the occlusion map baked from the game's
                rays, `bake.rs` and `store.rs` plain code, `probe.rs` the game's rays)
  combat/       fight, hits, aim (what the local player aims at, for the server), blasts/
  net/          session/ (the thread), reconnect, telemetry/ (batches written and sent)
  pages/        host/, compose/ (with screen_swap: the device's view hook the phone's and the models'
                screens share), dui/, files, notice, permissions (what the launcher says the player allows), voice_badge (the voice's sign),
                console (the field for the RCON password, in a page of the framework's own),
                phone_apps/ (the apps of a server on the phone's screen: `state` and `back` plain
                code, `open` the view and its life, `list` the framework's list page, `pointer`
                the mouse on the phone's screen),
                social/ (the player's own overlay: rule.rs, hands.rs and pad.rs plain code,
                link.rs the launcher and the host's links; see "The player's own overlay")
                capture/ (the player's consent to captures, its prompt, the launcher's list of recordings),
                screen_grab (a screen recording's frames, copied at the present by compose/grab)
  capture/      recordings of the player for the server: the orders, each recording's life,
                the microphone's clip, screen/ (the screen's frames made NV12, Windows' H.264
                encoder, encoder/jpeg/ (our own baseline JPEG encoder) and encoder/fallback
                (Motion JPEG without an H.264 encoder), budget (its bytes and frames, pure),
                choice (which encoder), the recording's thread), the capture stream's upload;
                screen/sound/ (the recording's sound: slots and pass stand in three methods of
                Windows' own spatial sound classes while a recording runs, the one place the
                framework changes a table of Windows'; voices, the pages' rings, timeline, Windows'
                AAC encoder)
  voice/        proximity voice in this game: run (the settings thread and the engine's life),
                carrier (the seat's voice lane), talk (the key), scene, settings, report,
                effects (the server's table of voice effects, for the engine),
                speech/ (GPL: noise suppression, levelling, the open microphone's gate)
  ingame/       mailbox, scripts, drivetrain (a car's gears, for
                `Drivetrain.Read`)
  gfx/          game movies: movies (the resources' movies, behind a `Player`), apply (the game's
                Scaleform player as that `Player`), probe/ (the development probe)
  gameui/       mod.rs (GPL), menu, runner, interactions, pause/ (resources' pages in the game's
                pause menu, and its probe)
  prompts/      (GPL)
```

| Module | May use |
|---|---|
| `platform` | nothing of the crate (exception: `settings.rs` names the GPL game UI's setting `gameui::POSITION_PROMPTS`) |
| `game` | `platform` |
| `natives` | `platform`, `game`, `world::registry` |
| `world` | `platform`, `game`; across its features only `registry` (exception: `streets` adopts and reads `vehicles` and `peds`); `mod.rs` (the session's lists) also the steps of `combat` and `gameui` it calls in their old order |
| `combat` | `platform`, `game`, `world::registry` (exception: the fight tells `world::others` a death and `world::peds` damage) |
| `voice` | `platform` |
| `gfx` | `platform` |
| `ingame` | `platform`, `game`, `world::registry`, `voice`, `gfx` (their in-game calls) (exception: the mailbox answers pages through `pages::host`) |
| `gameui`, `prompts` | `platform`, `game`, `world::registry` (exception: `gameui/mod.rs`, GPL, asks `prompts::native_ui`); the character switcher `ingame::screen_text` and `world::look` |
| `pages` | `platform`, `ingame`, `prompts`, `gfx` (the game movies come with the page files) (exception: `files.rs` routes the server's pushes to the `natives` queue and to `gameui`) |
| `capture` | `platform`, `pages`, `voice` |
| `net` | `platform`, and the `mod.rs` of `world`, `combat`, `pages`, `gameui`, `voice`, `assets`, `capture` |
| `frame` | everything above |
| `attach` | everything |
| `selfhost` | `platform`, `pages`, `attach`: what ROME VI's own game client does for the framework, done by itself in another runtime (`docs/design/ROMEVI-MOD.md`) |

Each exception is written in `scripts/layers/romevi-client.toml` with its reason; removing one
means changing which side calls which, a change of behaviour, so they stay until such a change is
made for its own sake.

The framework's own calls name their native with `native!("NAME")` (`game/natives/named.rs`):
each call site keeps the table's entry in a `static` of its own, found on its first call, so a
call in the frame does not search the table by name. Names that come from scripts are searched on
every call; so are the plain names of the ported GPL files, which are edited only where a fix needs
it. A test reads
every `native!` from the source and checks that each is in the table and gives the entry a search
by name gives (`game/natives/named_tests.rs`), and the native-call pin reads `native!("NAME")` as
`"NAME"`.

`std::env::var` is read only in `platform/settings.rs`, `platform/launcher.rs` and `attach/`. The
order of the per-frame steps (streets before vehicles before peds before objects before others;
hits before the ordered fight and blasts) is behaviour: it lives in `frame/schedule.rs` alone and
is pinned. Its first step takes `Session::frame_view` (`platform/session.rs`), the session's
status, own id, in-world flag, shared entities and other players under one lock; every later step
reads that view, not the session, so a frame sees one session and takes its lock once.

## The player's own overlay

The overlay (friends, messages, servers, settings) slides over the game when the player
presses its key. It is the launcher's page in a host of its own: the same program as the pages'
host with `--social`, in another AppContainer (`ROMEVI.Social`), started by the launcher through
`romevi-nui.exe --social-start` and answered by it on two pipes. `romevi-nui/src/social/` has its
words, its table of addresses and its rules; `docs/design/refactor/pins/social-ipc.txt` pins every
line, since the launcher writes them too; `examples/social.rs` is a made-up launcher that goes
through all of it (`--check`).

What must stay true, and where it is held:

- **Nothing a server reaches names it.** No order, function, event or hook leads to
  `pages/social`, and the session is not told of it; `pages/social/tests.rs` reads the source for
  who may.
- **A server's page cannot open its links.** They have random names and an access list of the
  player's user alone, which no AppContainer passes; `romevi-nui/tests/social_isolation.rs` tries
  it from inside one. The launcher's pipe and secret are taken out of every host's environment.
- **The game's process gets the picture, one number and the names of the two links**, never a
  message, a name or a token. It opens the picture to read alone, and writes input only.
- **It closes as the cover of a switch goes up**, by the framework itself; the player may open it
  again under the cover.
- **It loads nothing from the web but the portal's public pictures**: messages come from the launcher.
- **The input is asked for first** (`attach/input.rs`): while the overlay is open the pages, the
  in-game functions and voice get a poll as of a window that is not in front, so a page keeps its
  focus and the server hears nothing. Its key is never passed on. What was held when it closed is
  the game's again once it is let go.
- **It is drawn last** (`compose/draw.rs`, `draw_all`), after the copy for a server's photo and over
  all a server shows; closed, it records no command.
- **Its host may die.** The next poll gives the game its input back, and the key asks the launcher
  for another.

## Per-server state and the switch

A game run can see more than one server: a switch in place (`frame/switch/`, which the
launcher allows for every online start with `ROMEVI_SWITCH_IN_PLACE=1`) leaves one server and joins the
next without restarting. Two words keep it apart from a reconnect:

- **Forget**: drop the framework's own state of a server (each module's `clear`, which
  `world::clear` walks for a reconnect: the same server sends it all again).
- **Undo**: put the game back as it was before any server (each module's `leave`): delete what
  the framework made (copies, stand-ins, blips, the cars the player brought in), give back what
  it changed (the wanted level, the stamina drain, the HUD, the map's fog and holds, interior
  sets, the clock and weather), then forget.

`frame/switch/inventory.rs` holds `PARTS`, the single list the switch walks: each part's name,
its `leave(&Game)` and its `holds() -> bool` (anything of a server still held, for the census).
The stages (`frame/switch/machine.rs`, a rule tested without the game) advance on facts with one
named limit each: cover, leave (the old session's thread runs its teardown), resources, world
(every part's `leave`), pages, recycle (a fresh framework script thread, `platform/recycle.rs`
read by `attach/tick.rs`), census, join (`platform/target.rs` replaced, a new `Session` put in
`platform/session.rs`'s holder), arrive (the join hold armed again, `Rule::for_switch`). Any part
that still holds fails the census, and the launcher restarts the game instead.

A join from single player (`frame/switch/entering/`) has stages of its own: ready, cover, join, story,
arrive. Only `story`, after the server let the player in, ends the player's own story; a failure before
it gives the story back (`docs/design/ROMEVI-MOD.md`, "Joining from single player"). What it places in
the running game is `attach/parts.rs`, the one list a start uses too.

Both are covered by the way over the sky (`world/sky/`, a rule tested without the game): the game's switch
camera pulls out, its own loading screen is up while the stages go on, and the camera comes down at the
spawn. It has a tick of its own before the stages', as it outlives them. What the server's resources take over
of it (`LoadingScreen`, `SkyCamera`) stands beside that rule: `kept.rs` for the loading screen, `held.rs` for
the camera, by the server's last wish in `platform/sky.rs`. The server's side is `world/sky/`.

`frame/switch/statics.tsv` names every static of the in-game crates (the statics pin) with what
a switch does with it: `server` and the part that puts it back, `run` (kept for the game run)
or `thread`, each with its reason. Its tests fail when a static has no row or a `server` row names
no part.

To add a module that holds something of a server: give it a `leave` beside its `clear` (in a new
`leave.rs` of the module where its file is near the size limit) and a `holds`, add a row to
`PARTS`, and a row in `statics.tsv` for each new static.

What is decided or still open:

- **The default.** Switching in place becomes the default once the owner has tested it in the
  game. To be found out first: what the game frees when the framework's script thread ends, whether anything grows over
  ten switches back and forth (pools, memory, the census), whether the game keeps drawing while
  pages go, whether each undo is seen (map, stamina, weather and clock, police, looks), and
  whether anything shows between the fade and the drawn cover.
- **The portal.** Nobody comes on a server while the ROME VI portal cannot be reached: not by a
  join, not by a switch, and not by taking a seat back after a lost connection
  (`net/session/portal.rs`).
- **The story's holds on places** that the framework released for a server stay released until
  the game restarts: the story no longer runs to hold them again. The next server's own settings
  still apply.
- **Streamed files.** A game that was given a server's streamed file or texture switches by
  restart (`assets::gave_anything`). To switch in place after one, a file has to be withdrawn: a
  replaced slot that is not loaded gets its earlier handle and resource bits back, an added name
  is taken out, a slot that cannot be withdrawn fails the census, and a file the next server
  streams too, with the same hash, stays. Not started: how the game takes a slot back is not
  known yet.

## Looks (protocol 20)

Who each player is drawn as. One path, server to games; extend it (an appearance of more than
the wardrobe, for example) by adding to `romevi_session::Look` and these steps, not beside them.

- **The value.** `romevi_session::Look`: a ped model key (u64) and up to `MAX_LOOK_PIECES` (64)
  wardrobe pieces (u32 hashes), in the order they are put on. `Look::check` is the one rule of
  what a look may be; the server checks a script's look with it, the game every order.
  A look's `height` is one of `LOOK_HEIGHTS`; the client's `game/height.rs` gives it to each ped it
  dressed with the game's own native, reads it back once a second, and answers `heightless` when the
  game has none. A height is taken away only by making the person again.
- **Server, pure rules.** `world/looks/` (`Looks`): each player's current look, the orders
  waiting for an answer (by token, with a deadline), the spawn holds by (player, resource),
  and the previews by resource. `answers.rs` ends orders (answer, deadline, a game gone);
  `holds.rs` is the hold. An order not made after a newer one of its kind was sent is
  `replaced` (the script's `SkinResult.replaced`). No clock: `now` is an argument.
- **Server, carried out.** The resources host owns a `Looks` (`resources/host/looks.rs`):
  `player:SetSkin`/`ClearSkin`/`PreviewSkin` order the player's own game (`look`,
  `lookPreview`) and settle the script's promise on `look.made`; a made look is told to every
  game (`looks`, one entry), and a game whose push stream opens gets every look. A look made is
  saved for the account (`app/looks/store.rs`, `db/world.sqlite`); at a returning player's
  free roam the host orders it (`Asked::Join`) and their spawn waits for the answer or
  `JOIN_WAIT`. `skin_clear` (console) acts on the store only.
- **Client, own player.** `world/look/`: `orders.rs` reads `look` and `lookPreview` into an
  inbox; `own.rs` makes the ped hidden (`game::making`), dresses it (`game/dress.rs`, the
  paced queue of `romevi_game::outfit`), then moves the player into it (`CHANGE_PLAYER_PED`),
  the story ped hidden and frozen, and keeps it (moves back, or makes again) once a second;
  `preview.rs` keeps the one preview person: the same model is changed in place (`change.rs`
  plans what comes off and goes on), another is made hidden and swapped in once dressed, and
  newer orders wait while one is under way (the newest wins). The player's own ped is changed in
  place the same way (`own_change.rs`: the same model and height, the look made known and the
  player its ped; the queue's `Own` pieces); anything else, or a change that did not take, makes
  a new ped. Two changes of the player's own ped are `MIN_BETWEEN_CHANGES` (8 s) apart; a change
  in place is not one, and a newer order waits for it.
  The step runs inside `world::tick` (after the spawn step), not in `frame/schedule.rs`.
- **Client, others.** `world/others/look.rs` keeps the `looks` entries; a stand-in whose
  player has a look is made of that model and dressed the same way (`dress_stand_in`), and
  made again when the look changes.
- **Dressing.** `romevi_game::outfit` (GPL, ported from SixM): `queue.rs` paces put-ons per
  ped and per frame; `strip.rs` plans what comes off; `mod.rs` holds the game addresses,
  checked by their bytes (`supported`); a build without them makes people undressed and logs
  `look: this game build does not have ...`. `game/dress.rs` (GPL) drives a job per ped:
  strip, put on, read back (`IS_META_PED_USING_COMPONENT`), and reports what is missing.

- **Never bare.** A look whose every piece the game refused (`own::bare`) is not made: the
  player stays as they are rather than being moved into a body with nothing on.

## Vehicle looks, blips and markers (protocol 20), weapon attachments (protocol 21)

- **Vehicle state (protocol 29).** A vehicle's plate (`romevi_session::plate::Plate`), dirt (in
  `DIRT_STEPS`) and engine lock are fields of `VehicleDetail`, beside its radio, so they go with
  the entity in the views and need no "forget" step. The server's rules are
  `world/rules/vehicles/state.rs` (`set_plate`, `read_plate`, `set_dirt`, `read_dirt`,
  `lock_engine`, `set_engine_on`), the Lua primitives `resources/api/vehicle/state.rs`; a plate
  change is the event `romevi:vehiclePlateChanged`. The game's step is
  `world/vehicles/state.rs` and `state_plate.rs` (the decisions, over a `Workshop` the tests
  fake) and `state_game.rs` (the natives, and the plate in memory through
  `romevi_game::entities::number_plate`), run after the radios.
- **Vehicle condition (protocol 34).** The broken doors, tyres and windows and a count of repairs
  (`romevi_session::condition::VehicleCondition`) are the last field of `VehicleDetail`. The
  server's rules are `world/rules/vehicles/condition.rs` (`set_condition`, `repair_vehicle`,
  `read_condition`), the primitives `resources/api/vehicle/condition.rs`, the event
  `romevi:vehicleConditionChanged`. The game's step is `world/vehicles/condition.rs` (over a
  `BodyShop` the tests fake) and `condition_game.rs`, run after the state step. No change raises
  the vehicle's generation: the simulating game changes the parts of its live car and never takes
  a body up for it.
- **Vehicle alarms (protocol 42).** Whether a car's alarm sounds is `VehicleDetail::alarm` (a bit of
  the detail's second byte); since when is `World::alarms` (`world/vehicles/alarms.rs`). The
  rules are `world/rules/vehicles/alarm.rs`: `set_alarm` (`vehicle:SetAlarm`), `said_alarm`
  (`vehicle.alarm`: on from the simulating game, a rider's or a player's within
  `ALARM_CLAIM_RANGE` in the same bucket, never of a wreck; off from the simulating game only) and
  `end_stale_alarms` (wrecks, vehicles gone, `ALARM_LONGEST`), run with the entities' upkeep; each
  change is the event `romevi:vehicleAlarmChanged`. A sounding alarm is heard as far as a horn
  (`world/sight/loud.rs`). The game's step is `world/vehicles/alarm.rs` (over a `Siren` the tests
  fake) and `alarm_game.rs`, run after the state step: the game's own alarm (its natives:
  `NATIVES-TRACED.md`, "A car's alarm").
- **The gas stations' Repair.** The game's own service mends the car and the game's
  own money pays (booked as any `money.moved`). A game that sees a copy at a station mended says
  `vehicle.repaired`, to a server that names `vehicle_repair_service` in its features (`romevi-client` `world/vehicles/condition_service.rs`, decisions only, asked
  by the keeping of `condition.rs`); the rule is `world/rules/vehicles/repair_service.rs`
  (`judge_repair_service`: `gas_stations` and `vehicle_repair_service` on for the player, the car
  standing at a station beside them, `REPAIR_EVERY`; then the mend of `vehicle:Repair`), called by
  `Hub::repaired`. `repair_at_station_likely` keeps a health rise there from being said under
  `vehicle_repair_from_game`. The row is left out by `romevi_game::repair_service`, set from
  `frame/game_settings.rs`; the place both rules share is `world/rules/vehicles/at_station.rs`.
- **Vehicle looks.** `romevi_session::VehicleLook` (a preset hash and up to 256 part hashes,
  `check` the one rule). The server keeps them in `World::vehicle_looks`
  (`world/vehicles/looks.rs`), sent to everyone as `vehicleLooks` when one changes and in full
  when a push stream opens, and forgotten with the vehicle (in `World::sync`). The game
  (`world/vehicles/looks.rs`, `looks_game.rs`) fits a look on its copy once the car stands still
  and empty: the preset (`VI_SET_VEHICLE_LOOK_PRESET`), then each part the game has a slot for
  (`_GET_VEHICLE_MOD_ITEM_SLOT`; a paint only if `_GET_PURCHASABLE_PAINT_RGB` knows it) through
  `VI_APPLY_VEHICLE_LOOK_RECIPE`, the siren put back, and reads back what took
  (`_GET_CURRENT_MOD_ITEM_IN_SLOT_ON_VEHICLE`), up to five passes. It remembers which parts it
  fitted on that copy: a new look (or none) takes the ones it leaves out off first
  (`VI_REMOVE_VEHICLE_LOOK_RECIPE`), in the same wait; parts it did not fit are not touched.
- **Vehicle parts, paint among them.** Everything on a car is a part in a slot, so its look is a list of
  parts (`romevi_session::vehicle_parts`). The simulating game says the list (`vehicle.parts`) once it
  settled and when it changed there; the server (`world/vehicles/parts.rs`, rules in
  `world/rules/vehicles/parts.rs`) keeps it with what resources changed since (`on`, `off`) and a
  revision each change raises, so a reading that crossed a change is refused. It does not know the
  parts' slots: the simulating game makes the change and reads the list again. Told with the order
  `vehicleParts`, to the games that show the vehicle and said `vehicle.parts.support`; every other game
  still gets `vehicleLooks`, with what resources gave. What is checked: who reads, the revision, at
  most 256 parts, none twice, the liveries among them, and a budget (`vehicle.parts`). Whether a part
  belongs to the model is not: over half of the parts on a street car are not in its model's own list.
  The game: `world/vehicles/parts.rs` (pure, over a `Bench`), `parts_game.rs`,
  `romevi_game::entities::fitted_parts` (the list, read in memory). Paint names:
  `romevi-script/data/vehicle-paints.tsv`, `classes/vehicle/paints.rs`. A personal vehicle's record
  keeps the list (`fitted`).
- **Vehicle upgrades.** `Vehicle.GetUpgrades(model)` reads `romevi-script`'s
  `data/vehicle-upgrades.tsv` (model, slot, family, level, part; built by the docs' catalog
  script from the game catalog, read once with `include_str!`) through `classes/vehicle.rs`
  (`vehicleUpgrades`). No wire change.
- **Wardrobes.** `Wardrobe.GetCategories`, `GetPieces`, `GetOutfits`, `GetCategory` and
  `GetVariants` (a server-only group) read `romevi-server`'s `data/wardrobes.txt`: every ped
  model's pieces by category, which models are people, which categories are of styles (`e`,
  listed for every person) and of several pieces (`s`, the tattoo categories), the colour keys
  (the kit files' states) a model's wardrobe holds each piece in besides `base`, and the game's
  outfits as positions in a model's wardrobe with the colours they wear. romevi-docs'
  `scripts/catalog-wardrobe-table.py` makes it from the local
  game catalog (keys and category words only; about 7.5 MB, so the server binary grows by that
  much; nothing of ExtendedShops' tables is read to make it). `resources/api/wardrobe/table.rs`
  reads it once with `include_str!` and a `LazyLock` and panics with the first bad line (a test
  reads it whole); `resources/api/wardrobe.rs` lists from it. It is in the server crate, not in
  `romevi-script`, so the in-game Lua DLL does not carry it. The table lists and never refuses:
  `SetSkin` and `PreviewSkin` check shape only and the game's `missing` says what did not go on.
  A test compares it with the framework's every-style table (read at test time, never copied)
  and counts the styles neither of the item database nor in that table (`STYLES_NOT_BROUGHT`,
  which only shrinks).
- **Colours in skins (protocol 23).** A `romevi_session::Look` carries `variants`, `(piece, colour
  key)` sorted by piece (`check_variants`: each of a listed piece, none twice, no key 0); `look`
  and `lookPreview` have them, `looks` has them by player; none is sent when a look has none. The
  server's database keeps them in the `looks` table's `variants` column (a database from before
  gets the column, its rows read without). In the game, `world/look` hands a look's colours to
  the dresser (`dress::colour`) after `every_style` has the look; `outfit::put_on` asks for the
  colour when the item has it in the model's context (`VALID`), else the normal colour
  (`PutOn::Plain`, told back in `missing`). A colour changed on the preview person takes its
  category off and on again (`change::change_of`'s `recoloured`).
- **Weapon attachments (protocol 21).** `romevi_session::weapon_attachments` (`check`: at most
  40, none 0, none twice). The resources host keeps them with the player's kit
  (`resources/api/player/attachments.rs`) and tells every game in the world `weaponAttachments`
  (player, weapon, list) when they change, a player's own again after each spawn, everyone's to a
  game that spawns, and an empty list when the player leaves. The game
  (`world/attachments/`: `orders.rs`, `keep.rs` pure behind the `Armoury` trait, `game.rs`)
  looks every half second at the weapon in each listed player's hand (their own ped or stand-in):
  when it is the listed weapon, the missing keys go on in one `_ADD_WEAPON_OBJECT_COMPONENTS`
  (a list laid out by `romevi-game`'s `entities/weapons/attachments.rs`), keys a newer list drops
  come off (`_REMOVE_WEAPON_OBJECT_COMPONENT`), and a key still missing after five adds is given
  up for that weapon object.
- **Blips and markers.** The registry is `world/marks/` (pure: who sees which, who is inside a
  marker with a hysteresis edge, which hooks fire); the resources host holds it
  (`resources/marks.rs`), refreshes players from the hub, sends `blipPut`, `blipMove`,
  `blipDrop`, `markerPut`, `markerDrop`, `marksClear` through the push stream and fires
  `Marker.OnEntered`/`OnLeft`. The game (`world/marks/`) keeps blips (`blips.rs`, at most 16
  made a frame; a far target's blip glides between the places told, `glide.rs`) and the 16 nearest markers within 75 m (`markers.rs`, made with
  `_CREATE_MARKER` from an object built in `game.rs`).
- **Population refused at the source (an experiment).** `romevi_game::hooks::population`
  replaces the two calls of the game's ped creator and the vehicle creator's "may be made" call,
  only with the developer switch `ROMEVI_POPULATION_AT_SOURCE` (`platform/settings.rs`); the pure
  `refuses(rule, ...)` decides. The client's `world/streets/source.rs` builds the `Rule` from the
  streets' state each tick and logs the hooks' counts beside the streets' deletions.
- **Broken and looted map objects (protocol 32).** `romevi_session::map_object` (`MapObject`:
  model, position, state bits `BROKEN`/`LOOTED`; the packet `map.object`, the order
  `mapObjects`). The server holds them per bucket in `world/objects/map.rs` (`MapObjects`: held
  objects, who was told what, each player's report allowance); `world/rules/map_objects.rs`
  takes a report, a resource's set or reset, and the upkeep from `take_sync` (expiry by
  `map_object_reset_seconds`, games told as they come within 150 m). `romevi_game::map_objects`
  reads the object pool (entry 4) without calling the game (`pools::each_live`): each live
  object's place, archetype and the broken and looted bits. The game (`world/map_objects/`:
  `orders.rs`, `watch.rs` pure behind the `Scene` trait, `game.rs`) looks every half second
  within 25 m at the end of the objects' frame step, reports gained bits, and gives what the
  server holds with `_DAMAGE_OBJECT_FRAGMENT_BY_INDEX`, `BREAK_ENTITY_GLASS`,
  `_SET_ENTITY_FULLY_LOOTED` (state 0: `FIX_OBJECT_FRAGMENT` and un-looting).

## Sits (protocol 27)

- `romevi_session::sit` (`Sit`: the scenario's type or 0, the seat's place, a heading of
  `0..360`; `check` the shape, `holds_at` within 2 m). The game (`world/sitting/`, `watch.rs`
  pure) tells `player.sit` when its player settles in a scenario and when the sit ends. The
  server (`world/sits.rs` pure, `world/rules/sits.rs`) takes it from a player on foot and alive
  within 2 m of their state, at most four new seats in ten seconds, ends it itself after a sync
  whose state leaves the seat or when the player is gone, and tells every game `sits` (all of
  them when a push stream opens). The game (`world/others/sit.rs`) starts the sit on the
  stand-in at the game's nearest scenario point (a type from the network reaches a task only
  when the game finds a point of it there), reads it back, and stops it gently; while it plays
  the stand-in is neither walked nor put.

## Adding to a protocol that is out

A game and a server talk only when their protocol numbers are the same (`romevi_session::VERSION`).
Protocol 42 is out, in servers and mods players have, so its number stays while everything new can be
left out by a side that does not know it:

1. The server names what it has among the systems of the order `features`
   (`world::features::Features::order`). Older games keep names they do not know and never read them.
2. A game that finds the name says once a session that it knows it (a packet `<thing>.support`, with
   what it can do), and says it again to every new session (`told_again_tests.rs`). A server that does
   not name it is never sent the packet: an older one would refuse it.
3. Only a game that said so is sent the new packets and orders. **An order or packet an older game
   cannot read ends its push stream**, so none goes to `Decisions::everyone`.
4. What is already on the wire keeps its bytes: views and syncs are read by position, so a new field in
   them needs a new protocol number. A packet of named fields may gain one with a default.

| Announced | The game answers | What follows | In |
| --- | --- | --- | --- |
| `sky_camera` | `sky.support` | the loading screen and the camera over the sky | `romevi_session::sky` |
| `character_switcher` | `ui.switcher.support` | the character switcher | `romevi_session::gameui::switcher` |
| `phone_apps` | `phone.apps.support` | resources' apps on the phone | `romevi_session::phone::apps` |
| `console_sign_in` | `console.support` | the field for the RCON password | `romevi_session::console` |
| `vehicle_repair_service`, a game system | nothing | `vehicle.repaired`, from the game | `ToServer::Repaired` |
| `syncEvery`, a field of `features` | nothing | syncs closer together than 50 ms, see below | `Features::sync_every` |
| `aimAssist`, a field of `features` | nothing | what the game does with its aim help; the switch is the game system `aim_assist` | `romevi_session::features::aim` |
| `ped_fights` | `ped.support` | the order `pedFights`: falls and fight styles | `romevi_session::entity::fall` |
| `vehicle_parts` | `vehicle.parts.support` | the order `vehicleParts` in place of `vehicleLooks`, and `vehicle.parts` from the game | `romevi_session::vehicle_parts` |

`syncEvery` is a field with a default, not a name among the systems: how far apart, in milliseconds, the
server takes this game's syncs. An older server does not say it and an older game does not read it; both
keep to 50 ms and to the bytes they had (`packet.to_client.order.features` and `.paced` in the wire pins).
`aimAssist` is another (`.aimed`): without it a game leaves its player their own aim help.
A faster end keeps more views and samples as baselines (64, not 32). Neither makes a delta against one an
older end no longer has (`romevi_session::state::everyone_keeps`).

`romevi_session::lib.rs` lists what each number brought, and below protocol 42 what came since.

## Ped falls and fight styles (protocol 42, announced)

- Negotiated as every addition since protocol 42 came out ([Adding to a protocol that is
  out](#adding-to-a-protocol-that-is-out)): the server names `ped_fights` among the
  features' systems, a game that finds it says `ped.support` once a session, and only such a game is
  sent the order `pedFights` (`romevi_session::entity::fall`, `order::PedFights`). The views stay as
  they are.
- The server's rules are `world/rules/ped_fights.rs` (`knock_down`, `set_fight_style`,
  `ped_support`); the refusals and the get-up allowance are in `world/peds/fights.rs`; the time a ped
  counts as down and its style are in `Life`, the game's word is `Seat::ped_support`; the Lua
  primitives are `resources/api/ped/fighting.rs`.
- A fall goes to the simulating game alone. Its reports say that the ped lies (`ped::LIMP`), and every
  other game's copy lies down by them, as for any fall of a simulated ped (`world/peds/falls.rs`):
  games that never heard of the order show it too.
- The game: `world/peds/knock_down.rs` (the fall's steps, pure, over a `Body` the tests fake) and
  `fights.rs` (the order, the natives, the fight style). A ped goes limp through the game's relax
  message, `romevi-game/src/pose/limp.rs` (GPL; its notice in the file and `NOTICE.md`), only when
  the function's 16 entry bytes match. The bytes were read in the image of build 1.0.2.1; the fall
  was not looked at in the game yet.

## Sizes

| What | Aim | Limit |
|---|---|---|
| A source file (code lines; tests, comments and blank lines not counted) | 150 to 350 | 500 |
| A test file | | 900 |
| A function | up to 40 lines | 70 |
| A function that is one `match` whose arms are one call each | | 120 |
| `lib.rs`, `main.rs` and `mod.rs` | the module list and re-exports | 150 |

The ported GPL files are exempt (`crates/romevi-prompts/**`, `romevi-game/src/callhook.rs`,
`romevi-game/src/prompts.rs`, `romevi-game/src/ui/**`, `romevi-game/src/outfit/**`,
`romevi-client/src/prompts/**`, `romevi-client/src/gameui/mod.rs`, `romevi-client/src/game/dress.rs`,
`romevi-game/src/guards/**`, `romevi-game/src/clock/**`,
`romevi-game/src/pose/**`, `romevi-client/src/voice/speech/**`); so are data tables and generated code, each listed with a reason.

## The checks

| Script | Reads | What it checks |
|---|---|---|
| `scripts/check-licenses.py` | `scripts/license-map.toml` | every file names the license of its path |
| `scripts/check-layers.py` | `scripts/layers/<crate>.toml` | the crates a crate names, the modules a module references, forbidden words, class stems |
| `scripts/check-sizes.py` | `scripts/sizes/<crate>.toml` | file and function sizes |
| `scripts/check-packaging.py` | `$allowed` in `scripts/Package-Server.ps1` | the server package takes every example file |
| `scripts/pins.py --check` | `docs/design/refactor/pins/` | what in-game code does, read from the source |

Each layers file has a `[known]` list and each sizes file `[[exception]]` entries: what is wrong
today. They may only get shorter. A new violation is fixed, not recorded; `--prune` removes entries
that no longer occur. A layers file's `[plan]` table says where a module that has not moved yet
belongs; it is checked as if it were there already.

### Pins

Code that only runs inside the game has no test that can run it, so what it does is pinned:

| Pin | Where | What it proves |
|---|---|---|
| Native calls per function of `romevi-client` | `pins/natives.txt` | a move or split kept every call |
| The frame's steps in order | `pins/frame.txt` | the schedule moved whole |
| Hex numbers, byte strings and `const` values of `romevi-game` | `pins/game-constants.txt` | no offset, pattern or id changed |
| Exported functions with their signatures | `pins/exports.txt` | the DLLs' entry points |
| `unsafe` counts and every `// SAFETY:` text | `pins/unsafe.txt` | an `unsafe` block moved with its comment and none appeared |
| Statics of the client and game with type and first value | `pins/statics.txt` | no state changed kind or start value |
| Layouts of what crosses a DLL or process boundary | tests in their crates | `repr(C)` sizes and offsets |
| The protocol's bytes | `pins/wire.txt`, a test in `romevi-session` | the wire |
| The parsed starter files, every key of `server.toml` and the console's help | `pins/config.txt`, `pins/server-toml-keys.txt`, `pins/console-help.txt` | server.toml and the console |

A pin that changes on purpose is rewritten in the same commit (`python scripts/pins.py --write`, or
the test's own write switch), and the commit message says why.

## How to add

- **A class of the script API**: `romevi-script/src/api/<class>.lua`, `<class>.api.toml`,
  `<class>.examples.toml`; its Rust side, if any, in `romevi-script/src/classes/<class>.rs`; its
  server side in `romevi-server/src/resources/api/<class>.rs`. The stems match (checked).
- **A setting**: a `config::Setting` value in the module that owns it, in its module's list
  (`world/settings.rs` for the world's parts; `app/registry.rs` names each module's list):
  `Setting::live("console_name", place("table", "key"), takes, default, module_path!())`, or
  `Setting::start(...)` for one read at start only. The key is the console name without what the
  table already says. The reader, the console, `Server.GetSetting`, the reference and the JSON
  schema follow. Then: its `[[setting]]` in `config.api.toml`, its line in `server.example.toml`,
  its row in `docs/site/owners/server-toml.md`, and the pin of the keys
  (`ROMEVI_PIN_WRITE=1 cargo test -p romevi-server --test config_pins`).
- **A console command**: one entry in the table of its group under `console/commands/`. The
  reference follows; `config.api.toml` describes it
  (`cargo run -p romevi-api -- --check` names one that is missing).
- **An order from the server to a game**: one variant of `romevi_session::Order`
  (`romevi-session/src/order/mod.rs`), its body a typed struct in `order/bodies.rs` and its name
  a camelCase constant beside the others (the variant's serde tag). It travels as the packet
  `ToClient::Order` in the push stream's `DATA` frames (protocol 19); nothing builds it by name.
  The server builds the variant where the rule decides (`world/`, the script host's queues) and
  hands it to `Outgoing::Packets`; the game reads it in the feature's `orders.rs` with one `match`
  arm (`read(&Order) -> Option<...>`), and every other feature ignores it. Add a sample to
  `order/tests.rs` (`VARIANTS` counts them, and the round trip covers each) and one to
  `tests/wire_pins.rs` (`ROMEVI_PIN_WRITE=1` rewrites `pins/wire.txt`, said in the commit). A new
  order changes the wire: raise `romevi_session::VERSION`. A game's answer is a `ToServer` packet
  (the answer to a spawn is `ToServer::Spawned`), not an order.
- **A native call of the framework's own** (in `romevi-client`, outside the GPL files): name it
  with `native!("NAME")` and pass that to the `Game` method (`game.call(native!("NAME"), ...)`,
  `game.int(...)`, `game.entity(...)`): the call site finds the table's entry once and keeps it.
  The name must be in `romevi-natives/data/natives.tsv` (`game/natives/named_tests.rs` reads every
  `native!` from the source and fails on one that is not). The native-call pin
  (`pins/natives.txt`) counts it per function: rewrite it with `pins.py --write` and say so.
  Natives that only scripts call need nothing here: a script names them and they are searched at
  each call.
- **A crate**: a row in the table above with the crates it may use, `scripts/layers/<crate>.toml`
  and `scripts/sizes/<crate>.toml`, its `license` line in `Cargo.toml` and its path in
  `scripts/license-map.toml` when it is not the main license; a crate the runtime's build cache
  must see is named in `.github/workflows/release.yml`'s paths.

## Commits

Two kinds, never mixed: a **move** (files and items change place, bodies are identical, only `use`
lines and visibility change; review with `git diff --color-moved=zebra -M`) and an **edit**.

## Old path to new path

Filled in as code moves; parked branches are ported by it.

| Old | New |
|---|---|
| `romevi-client/src/attach.rs` (the four entry points) | `romevi-client/src/attach/exports.rs` |
| `romevi-client/src/attach.rs` (`attach`, `dll_dir`) | `romevi-client/src/attach/setup.rs` |
| `romevi-client/src/attach.rs` (`Tick`, `TICK`, `tick`) | `romevi-client/src/attach/tick.rs` |
| `romevi-client/src/settings.rs` | `romevi-client/src/platform/settings.rs` (`romevi_client::settings` kept) |
| `romevi-client/src/storage.rs` | `romevi-client/src/platform/storage.rs` (`romevi_client::storage` kept) |
| `romevi-client/src/launcher.rs` | `romevi-client/src/platform/launcher.rs` (`romevi_client::launcher` kept) |
| `romevi-client/src/log.rs` | `romevi-client/src/platform/log.rs` |
| `romevi-client/src/fatal.rs` | `romevi-client/src/platform/fatal.rs` |
| `romevi-client/src/features.rs` (`SESSION`, `tick`, `session`) | `romevi-client/src/frame/schedule.rs` (`crate::frame::{tick, session}`) |
| `romevi-client/src/features.rs` (`FreeRoam`, `FREE_ROAM`, `free_roam`) | `romevi-client/src/frame/free_roam.rs` |
| `romevi-client/src/features.rs` (`probe_log`) | `romevi-client/src/frame/probe.rs` |
| `romevi-client/src/features.rs` (`guests`) | `romevi-client/src/platform/settings.rs` (`guests`) |
| `romevi-client/src/ingame.rs` (`keys_log`) | `romevi-client/src/platform/settings.rs` (`keys_log`) |
| `romevi-client/src/nui.rs` (`strict_handles`) | `romevi-client/src/platform/settings.rs` (`pages_strict_handles`) |
| `romevi-client/src/natives.rs` (`Game`, `FAILED`, `failed`, `vector`, `entity`) | `romevi-client/src/game/calls.rs` (`crate::game::{Game, entity}`) |
| `romevi-client/src/local.rs` | `romevi-client/src/game/local.rs` |
| `romevi-client/src/census.rs` | `romevi-client/src/game/census.rs` |
| `romevi-client/src/natives.rs` (module doc) | `romevi-client/src/natives/mod.rs` (re-exports what other modules call) |
| `romevi-client/src/natives.rs` (`QUEUED`, `PER_FRAME`, `ANSWERS`, `SERVER`, `Request`, `QUEUE`, `ANSWERED`, `answer`, `request`, `answers`, `unsent`, `clear`, `find`, `tick`) | `romevi-client/src/natives/requests.rs` |
| `romevi-client/src/natives.rs` (`FRAMEWORK`, `Failed`, `ending`, `execute_in`, `execute`, `run`, `check_lock`) | `romevi-client/src/natives/execute.rs` |
| `romevi-client/src/natives.rs` (`Memory`, `MEMORY`, `with_memory`) | `romevi-client/src/natives/memory.rs` |
| `romevi-client/src/natives.rs` (`RUNNING_NAMES`, `RUNNING`, `CALLING`, `running_name`, `running`, `native_fault`, `described`, `fault_ending`, `faulted`) | `romevi-client/src/natives/fault.rs` |
| `romevi-client/src/natives.rs` (`Trace`, `TRACE`) | `romevi-client/src/natives/trace.rs` |
| `romevi-client/src/natives.rs` (`shared_local`, `me`, `player_ped`, `arrive`) | `romevi-client/src/natives/handles.rs` |
| `romevi-client/src/world.rs` | `romevi-client/src/world/spawn.rs` (`crate::world::{tick, environment}` re-exported) |
| `romevi-client/src/vehicles.rs` (`local`, `copies`, `making`, `kept`, `rider`), `peds.rs` (`local`, `copies`, `making`), `objects.rs` (`local`), `others.rs` (`stand_in`, `live`, `making`) | `romevi-client/src/world/registry.rs` (`vehicle`, `vehicles`, `vehicles_making`, `kept_cars`, `rider`, `ped`, `peds`, `peds_making`, `object`, `stand_in`, `stand_ins`, `stand_ins_making`, and `vehicle_of` for `vehicles::shared`), written by each feature's `publish`; the features' `tick` bodies are `advance` |
| `romevi-client/src/others.rs` (module doc) | `romevi-client/src/world/others/mod.rs` (`crate::world::others::{tick, Seen, kill}`) |
| `romevi-client/src/others.rs` (`FALLBACK_MODEL`, `LOAD_FRAMES`, `RETRY_FRAMES`, `STARTS_PER_FRAME`, `Body`, `Told`, `TOLD`, `TOLD_KEPT`, `first`, `step`, `failed`) | `romevi-client/src/game/making.rs` (`crate::game::making`) |
| `romevi-client/src/others.rs` (`SNAP_DISTANCE`, `TASK_EVERY`, `LEAD`, `Move`, `distance`, `plan`, `vector`, `put`, `walk`, `gait_of`, `pose_of`) | `romevi-client/src/game/motion.rs` (`crate::game::motion`) |
| `romevi-client/src/others.rs` (`REMAKE_FRAMES`, `StandIn`, `StandIns`, `STAND_INS`, `publish`, `kill`, `die`, `remove`, `own`, `next_making`, `restart`, `leave_car`) | `romevi-client/src/world/others/stand_in.rs` |
| `romevi-client/src/others.rs` (`MODEL_WAIT_FRAMES`, `first_model`, `ModelStep`, `model_step`, `follow_model`) | `romevi-client/src/world/others/model.rs` |
| `romevi-client/src/others.rs` (`CHECK_FIRST`, `CHECK_EVERY`, `check_due`, `Readings`, `check_line`, `check`) | `romevi-client/src/world/others/check.rs` |
| `romevi-client/src/others.rs` (`PASSENGER_REACH`, `follow`, `opening`) | `romevi-client/src/world/others/follow.rs` |
| `romevi-client/src/others.rs` (`Seen`, `tick`, `Presence`, `presence`, `worth_telling`) | `romevi-client/src/world/others/tick.rs` |
| `romevi-client/src/others.rs` (tests) | `romevi-client/src/world/others/tests.rs`; the making's and motion's tests in `game/making.rs`, `game/motion.rs` |
| `romevi-client/src/vehicles.rs` (module doc) | `romevi-client/src/world/vehicles/mod.rs` (`crate::world::vehicles::{tick, orders, requests, reports, clear, moved, adopt, state, parked, telemetry_entity}`) |
| `romevi-client/src/vehicles.rs` (`PROPOSAL`, `SEAT`, `SEAT_ORDER`, `KEPT`, `Order`, `read`, `orders`, `requests`, `reports`, `clear`, `moved`) | `romevi-client/src/world/vehicles/orders.rs` |
| `romevi-client/src/vehicles.rs` (`Copy`, `Vehicles`, `VEHICLES`, `publish`, `shared`, `telemetry_entity`, `adopt`, `guid`) | `romevi-client/src/world/vehicles/copies.rs` |
| `romevi-client/src/vehicles.rs` (`state`, `AT_REST`, `parked`, `place`, `take_up`, `wreck`, `record`) | `romevi-client/src/world/vehicles/body.rs` |
| `romevi-client/src/vehicles.rs` (`RELEASED_WITHIN`, `tick`, `advance`, `leave_bucket`, `left_behind`, `carry_out`) | `romevi-client/src/world/vehicles/tick.rs` |
| `romevi-client/src/vehicles.rs` (`PROPOSE_AGAIN`, `ASK_AGAIN`, `OUT_FOR`, `seat`) | `romevi-client/src/world/vehicles/seat.rs` |
| `romevi-client/src/vehicles.rs` (tests) | `romevi-client/src/world/vehicles/tests.rs` |
| `romevi-client/src/peds.rs` (module doc) | `romevi-client/src/world/peds/mod.rs` (`crate::world::peds::{tick, orders, requests, reports, clear, adopt, damaged}`) |
| `romevi-client/src/peds.rs` (`RELATIONSHIPS`, `Relations`, `read_relations`, `orders`, `requests`, `reports`, `clear`) | `romevi-client/src/world/peds/orders.rs` |
| `romevi-client/src/peds.rs` (`Copy`, `Armed`, `Peds`, `PEDS`, `publish`, `adopt`, `damaged`, `kill`, `record`, `state`) | `romevi-client/src/world/peds/copies.rs` |
| `romevi-client/src/peds.rs` (`ARRIVED`, `SETTLE`, `GO_TO_TASK`, `NO_TASK`, `target`, `start`, `animation`, `animate`, `ended`) | `romevi-client/src/world/peds/tasks.rs` |
| `romevi-client/src/peds.rs` (`GIVES_PER_FRAME`, `select`, `arm`, `apply`) | `romevi-client/src/world/peds/detail.rs` |
| `romevi-client/src/peds.rs` (`tick`, `advance`) | `romevi-client/src/world/peds/tick.rs` |
| `romevi-client/src/peds.rs` (tests) | `romevi-client/src/world/peds/tests.rs` |
| `romevi-client/src/objects.rs` (module doc) | `romevi-client/src/world/objects/mod.rs` (`crate::world::objects::{tick, orders, requests, reports, clear}`) |
| `romevi-client/src/objects.rs` (`PICKUP`, `KEPT`, `Answer`, `read`, `orders`, `requests`, `reports`, `clear`) | `romevi-client/src/world/objects/orders.rs` |
| `romevi-client/src/objects.rs` (`LOAD_FRAMES`, `STARTS_PER_FRAME`, `Body`, `Copy`, `Objects`, `OBJECTS`, `publish`, `record`, `state`, `create`, `made`, `apply`) | `romevi-client/src/world/objects/copies.rs` |
| `romevi-client/src/objects.rs` (`OPENED`, `DOOR_NEAR`, `DOOR_SEARCH`, `distance`, `door`) | `romevi-client/src/world/objects/doors.rs` |
| `romevi-client/src/objects.rs` (`REACH`, `CLAIM_AGAIN`, `tick`, `advance`) | `romevi-client/src/world/objects/tick.rs` |
| `romevi-client/src/objects.rs` (tests) | `romevi-client/src/world/objects/tests.rs` |
| `romevi-client/src/streets.rs` (module doc) | `romevi-client/src/world/streets/mod.rs` (`crate::world::streets::{tick, orders, requests, clear, moved, empty}`) |
| `romevi-client/src/streets.rs` (`STREETS`, `ANSWER`, `APPEARANCE`, `KEPT`, `Order`, `read`, `orders`, `empty`, `requests`, `clear`, `moved`, `forget_bucket`) | `romevi-client/src/world/streets/orders.rs` |
| `romevi-client/src/streets.rs` (`handle_value`, `Proposed`, `Deleting`, `Deletions`, `Streets`, `Dressing`, `STATE`, `cell_of`, `distance`, `guid`) | `romevi-client/src/world/streets/state.rs` |
| `romevi-client/src/streets.rs` (`LISTED_WITHIN`, `KEEP_OWN`, `MAKING_REACH`, `tick`, `Census`, `forget_gone`, `framework_known`, `making`, `near_making`, `Framework`) | `romevi-client/src/world/streets/tick.rs` |
| `romevi-client/src/streets.rs` (`CHECK_DELETION`, `Next`, `second_try`, `delete`, `check_deletions`, `deletes`) | `romevi-client/src/world/streets/deletions.rs` |
| `romevi-client/src/streets.rs` (`ASK_AGAIN`, `appearance`, `dress`, `put_on`) | `romevi-client/src/world/streets/appearance.rs` |
| `romevi-client/src/streets.rs` (`REACH`, `Look`, `Occupant`) | `romevi-client/src/world/streets/look.rs` |
| `romevi-client/src/streets.rs` (`WANDER_SPEED`, `WANDER_STYLE`, `answered`, `drive`, `dealt`) | `romevi-client/src/world/streets/answers.rs` |
| `romevi-client/src/streets.rs` (tests) | `romevi-client/src/world/streets/tests.rs` |
| `romevi-client/src/world/streets/orders.rs` (`empty`) | `romevi-client/src/world/registry.rs` (`streets_empty`, written by the streets' frame) |
| `romevi-client/src/places.rs` (module doc) | `romevi-client/src/world/places/mod.rs` (`crate::world::places::{tick, received, clear, holds}`) |
| `romevi-client/src/places.rs` (`mod grid`) | `romevi-client/src/world/places/grid.rs` |
| `romevi-client/src/places.rs` (`FOG_EVERY`, `FOG_ID`, `SHOULD_UPDATE`, `IS_REVEALED`, `REVEAL`, `RESET`, `Reveal`, `Walk`, `Step`, `reveal_step`, `Progress`, `walk`, `revealed_line`, `fog_due`, `fog_of_war`) | `romevi-client/src/world/places/fog.rs` |
| `romevi-client/src/places.rs` (`HOLDS_EVERY`, `HOLD`, `ATMS`, `SHOPS`, `REAL_ESTATE`, `NAMED`, `SHOP_TYPES`, `category`, `Decision`, `decide`, `Found`, `Holding`, `held_line`, `Holds`, `HOLDS`, `holds`) | `romevi-client/src/world/places/holds.rs` |
| `romevi-client/src/places.rs` (`CHECK_EVERY`, `Done`, `DONE`, `received`, `describe`, `wanted_entry`, `entry_line`, `tick`, `clear`) | `romevi-client/src/world/places/tick.rs` |
| `romevi-client/src/places.rs` (tests) | `romevi-client/src/world/places/tests.rs` |
| `romevi-client/src/indoors.rs` (module doc, `EVERY`, `wanted`, `due`, `LAST`, `tick`, their tests) | `romevi-client/src/world/indoors.rs` (`crate::world::indoors::tick`) |
| `romevi-client/src/indoors.rs` (`Flag`, `CAN_SPRINT_IN_INTERIOR`, `SHOP_SPEED_RESTRICTIONS`, `record_matches`, `known`, `flags`, `get`, `set`, `free`, their tests) | `romevi-client/src/game/ped_flags.rs` (the stand-ins call `crate::game::ped_flags::free`) |
| `romevi-client/src/world/spawn.rs` (module doc) | `romevi-client/src/world/spawn/mod.rs` (`crate::world::spawn::{tick, environment, orders, answers, clear}`) |
| `romevi-client/src/world/spawn.rs` (`SPAWN`, `SPAWNED`, `TELEPORT`, `GIVE_WEAPON`, `ARMOUR`, `KEPT`, `Order`, `ORDERS`, `DONE`, `GIVING`, `WAIT_LOGGED`, `WAIT_LOG_EVERY`, `read`, `orders`, `answers`, `clear`) | `romevi-client/src/world/spawn/orders.rs` |
| `romevi-client/src/world/spawn.rs` (`steps`, `select`, `guid`, `give`, `giving`, `waits`, `keep`, `tick`, `decided`) | `romevi-client/src/world/spawn/tick.rs` |
| `romevi-client/src/world/spawn.rs` (`RECEIVED`, `Reading`, `reading`, `time_of_day`, `SET_AT`, `SET_EVERY`, `CLOCK_RATE`, `clock`, `environment`) | `romevi-client/src/world/spawn/environment.rs` |
| `romevi-client/src/world/spawn.rs` (tests) | `romevi-client/src/world/spawn/tests.rs` |
| `romevi-client/src/fight.rs` | `romevi-client/src/combat/fight.rs` |
| `romevi-client/src/hits.rs` | `romevi-client/src/combat/hits.rs` |
| `romevi-client/src/blasts.rs` (module doc) | `romevi-client/src/combat/blasts/mod.rs` (`crate::combat::blasts::{tick, observe, orders, claims, hooks_status, clear}`) |
| `romevi-client/src/blasts.rs` (`EXPLOSION`, `PROJECTILE`, `FIRE`, `REFUSED`, `KEPT`, `Order`, `Claim`, `Pending`, `ORDERS`, `CLAIMS`, `HOOKS_TOLD`, `vec3`, `read`, `orders`, `claim`, `claims`, `hooks_status`, `clear`) | `romevi-client/src/combat/blasts/orders.rs` |
| `romevi-client/src/blasts.rs` (`LAUNCHES`, `MEASURE_FRAMES`, `ASSUMED_SPEED`, `LAUNCH_LIFE`, `SPREAD_REACH`, `SPREAD_TIME`, `CHAIN_REACH`, `CHAIN_TIME`, `KNOWN`, `LOCAL`, `BURNING`, `distance`, `length`, `Followed`, `Flying`, `Local`) | `romevi-client/src/combat/blasts/local.rs` |
| `romevi-client/src/blasts.rs` (`Sighting`, `sightings`, `decide`, `measure`, `observe`, `claimed_vehicle`, `record_claim`, `burning_code`) | `romevi-client/src/combat/blasts/claims.rs` |
| `romevi-client/src/blasts.rs` (`COPY_RANGE`, `COPY_LIFE`, `vector`, `entity_of`, `tick`, `explosion_args`, `copy_args`, `explode`, `fly`, `ignite`) | `romevi-client/src/combat/blasts/tick.rs` |
| `romevi-client/src/blasts.rs` (tests) | `romevi-client/src/combat/blasts/tests.rs` |
| `romevi-client/src/session.rs` (module doc) | `romevi-client/src/net/session/mod.rs` (`romevi_client::session` is `platform::session`, with `Session` and `Status`) |
| `romevi-client/src/session.rs` (`Status`, `State`, `Session`, `clock`, the `Session` methods the frame and the thread share: `publish`, `free_roam`, `free_roam_failed`, `others`, `entities`, `sample_age`, `shown_at`, `in_world`, `roster`, `status`, `leave`, `end`, `take_ending`, `set_status`, `pose`, `set_in_world`, `story`) | `romevi-client/src/platform/session.rs` (every layer reads the session's status here) |
| `romevi-client/src/frame/schedule.rs` (`SESSION`, `session`) | `romevi-client/src/platform/session.rs` (`crate::platform::session::{SESSION, session}`) |
| `romevi-client/src/session.rs` (`PING_EVERY`, `UPDATE_LAUNCHER`, `trust`, `unreachable`, `Session::{start, run, reconnect, get_back}`, `resolve`) | `romevi-client/src/net/session/thread.rs` |
| `romevi-client/src/session.rs` (`SYNC_EVERY`, `LISTEN_AGAIN`, `Session::play`, `final_error`) | `romevi-client/src/net/session/play.rs` |
| `romevi-client/src/session.rs` (`ROSTER_EVERY`, `Session::received`, `VIEWS_EVERY`, `UNREAD_IN_A_ROW`, `Line`, `ViewLog`, `turn`, `changed_bucket`) | `romevi-client/src/net/session/inbox.rs` |
| `romevi-client/src/session.rs` (`Entry`, `Seat`) | `romevi-client/src/net/session/seat.rs` |
| `romevi-client/src/session.rs` (tests) | `romevi-client/src/net/session/tests.rs` |
| `romevi-client/src/reconnect.rs` | `romevi-client/src/net/reconnect.rs` |
| `romevi-client/src/telemetry.rs` (module doc) | `romevi-client/src/net/telemetry/mod.rs` (`crate::net::telemetry::start`) |
| `romevi-client/src/telemetry.rs` (`MAX_RECORDS`, `PLAYER`, `player_allows`, `consent_answer`, `off`, `Entity`, `act`, `decision`, `Record`, `LIMIT`, `within`, `Record::valid`, `Recorder`, `RECORDER`, `allowed`, `push`, `record`, `actions`) | `romevi-client/src/platform/telemetry.rs` (every layer records: `crate::platform::telemetry::{record, Record, Entity, decision}`) |
| `romevi-client/src/telemetry.rs` (`POSITION_EVERY_MS`, `frame`) | `romevi-client/src/frame/telemetry.rs` |
| `romevi-client/src/telemetry.rs` (`Record::{players, write}`, `Header`, `batch`, `uuid`, `clock_unix_ms`, `parse_uuid`) | `romevi-client/src/net/telemetry/write.rs` |
| `romevi-client/src/telemetry.rs` (`BATCH_EVERY`, `BATCH_RECORDS`, `MAX_SPAN_MS`, `KEPT_BATCHES`, `BACKOFF`, `RENEW_BEFORE`, `CONTENT_TYPE`, `PLAYER_VARIABLE`, `CONSENT_EVERY`, `token_server`, `Token`, `Sender`, `Sent`, `start`, `Stop`, `take_records`, `run`, `split`) | `romevi-client/src/net/telemetry/send.rs` |
| `romevi-client/src/telemetry.rs` (tests) | `romevi-client/src/net/telemetry/tests.rs` |
| `romevi-client/src/nui.rs` (module doc, `HOST`, `HOST_FOLDER`) | `romevi-client/src/pages/host/mod.rs` (`crate::pages::host`, still `romevi_client::nui`; it names the public items of the files below) |
| `romevi-client/src/nui.rs` (`Input`, `KEYBOARD`, `POINTER`, `Polled`, `ESCAPE`, `ESCAPE_HOLD`, `EscapeHold`, `kept_from_game`, `changes`, `keys_for_functions`, `input`) | `romevi-client/src/pages/host/input.rs` |
| `romevi-client/src/nui.rs` (`Builtin`, `BUILTIN_SERVER`, `show_builtin`, `remove_builtin`) | `romevi-client/src/pages/host/builtin.rs` |
| `romevi-client/src/nui.rs` (`RESTARTS` … `QUIT`, `Arrivals`, `restart_for_network`, `settle`, `Heard`, `Health`, `seconds`, `judge`, `Failure`, `exit_name`, `Backoff`, `is_input`, `rest`, `Ended`, `supervise`) | `romevi-client/src/pages/host/watchdog.rs` |
| `romevi-client/src/nui.rs` (`Out`, `Shown`, `Nui`, `NUI`, `nui`, `start`, `follow_sound`, `host_path`, `launch`, `Nui::{wants_network, run, out, send, refocus}`, `listen`) | `romevi-client/src/pages/host/process.rs` |
| `romevi-client/src/nui.rs` (`release_focus`, `Nui::let_go`, `released`, `focused`, `picture`) | `romevi-client/src/pages/host/focus.rs` |
| `romevi-client/src/nui.rs` (`page`, `unload`, `pages`, `deliver`, `callbacks`, `fail`) | `romevi-client/src/pages/host/talk.rs` (one more file than the plan's: what the server and the pages say to each other) |
| `romevi-client/src/nui.rs` (tests) | `romevi-client/src/pages/host/tests.rs` |
| `romevi-client/src/compose.rs` (module doc, `Present`, `VERSION`) | `romevi-client/src/pages/compose/mod.rs` (`crate::pages::compose`, still `romevi_client::compose`) |
| `romevi-client/src/compose.rs` (`SHADER`, `VIEWS`, `Pipelines`, `Texture`, `Compose`, `COMPOSE`, `BROKEN`, `compile`, `Compose::new`, `Pipelines::get`, `transition`) | `romevi-client/src/pages/compose/device.rs` |
| `romevi-client/src/compose.rs` (`UPLOADS`, `Uploads`, `copy_rows`, `upload`) | `romevi-client/src/pages/compose/upload.rs` |
| `romevi-client/src/compose.rs` (`DRAWN`, `FRAMES`, `drawn_lately`, `present`, `Compose::{draw, draw_notice, blit}`) | `romevi-client/src/pages/compose/draw.rs` |
| `romevi-client/src/compose.rs` (tests) | `romevi-client/src/pages/compose/tests.rs` |
| `romevi-client/src/pages.rs` | `romevi-client/src/pages/files.rs` (`crate::pages::files::{Pages, deliver}`) |
| `romevi-client/src/notice.rs` | `romevi-client/src/pages/notice.rs` |
| `romevi-client/src/profile_prompt.rs` | `romevi-client/src/pages/profile_prompt.rs` |
| `romevi-client/src/ui/mod.rs` (GPL) | `romevi-client/src/gameui/mod.rs` (whole, unchanged; GPL paths in `LICENSE`, `NOTICE.md`, `CONTRIBUTING.md`, `scripts/license-map.toml`) |
| `romevi-client/src/ui/menu.rs`, `runner.rs`, `interactions.rs` | `romevi-client/src/gameui/menu.rs`, `runner.rs`, `interactions.rs` |
| `romevi-client/src/ingame.rs` | `romevi-client/src/ingame/mailbox.rs` (`crate::ingame::mailbox`) |
| `romevi-client/src/scripts.rs` | `romevi-client/src/ingame/scripts.rs` (`crate::ingame::scripts`) |
| `romevi-client/src/natives/execute.rs`, `fault.rs`, `memory.rs` | `romevi-client/src/game/natives/execute.rs`, `fault.rs`, `memory.rs` (`crate::game::natives::{run, execute, check_lock, faulted, native_fault, described}`: running a native is the game's side, which every layer may reach) |
| `romevi-client/src/natives/handles.rs` (`shared_local`, `me`, `player_ped`, `arrive`) | `romevi-client/src/world/registry.rs` (server id to game handle; the game UI and in-game functions reach it there) |
| `romevi-client/src/net/reconnect.rs` (`seconds`, `lines`, `UNTIL`, `until`, `show`, `hide`, `notice`) | `romevi-client/src/pages/notice.rs` (the notice's state beside its drawing; `follow`, which keeps it, is in `net/reconnect.rs`) |
| `romevi-client/src/ingame/scripts.rs` (`register_logger`) | `romevi-client/src/platform/log.rs` (where in-game functions' `print` goes) |
| `romevi-server`: the type `Shared` | `Hub` (`src/app/hub.rs`) |
| `romevi-server/src/lib.rs`: `Server`, `ServerOptions`, `Closer`, `bind*`, `run`, `set_owner`, `set_permissions` | `src/app/server.rs` (still `romevi_server::{Server, ServerOptions, Closer}`) |
| `romevi-server/src/lib.rs`: `Shared` (now `Hub`), `Requester`, `principals`, `is_admin`, `profile_call`, `playing_accounts`, `requires_*`, `lease_live`, `expire_lobby`, `world_settings`, `features` | `src/app/hub.rs` |
| `romevi-server/src/lib.rs`: `Lobby`, `Seat`, `Handover`, `GRACE` | `src/world/roster.rs` (`Seat<L>`, `Handover`, `GRACE`; `Lobby` is `World<SeatLink>`, the seat's connection side `SeatLink` in `src/app/lobby.rs`) |
| `romevi-server/src/app/hub.rs`: `Requester` | `src/world/roster.rs` (still `app::Requester`) |
| `romevi-server/src/app/lobby.rs`: `Lobby::{connect, pose, despawned, placed, remove, expire, retake, name}` | `src/world/rules/seats.rs` (`World` methods; `placed` takes the time) |
| `romevi-server/src/world/service.rs`: `now` | `src/app/hub.rs` `wall_clock` (the world database is given the time) |
| `Hub::send` | `Hub::dispatch` (`src/app/dispatch.rs`) |
| `romevi-server/src/lib.rs`: `clock`, `sync`, `answer_sync` | `src/app/sync.rs`; what a sync changes in the world `World::take_sync` (`src/world/sync.rs`) |
| `romevi-server/src/lib.rs`: `accept` | `src/net/accept.rs` |
| `romevi-server/src/lib.rs`: `Link`, `Links`, `word`, `StreamSlot`, `serve_connection`, `ordinary_end`, `keep_gap`, `refusal`, `MAX_STREAM_WORKERS`, `MIN_REQUEST_GAP`, `bind`, `unbind`, `hang_up`, `seat_of`, `serve_wire`, `serve_stream`, `authenticate` | `src/net/connection.rs` |
| `romevi-server/src/lib.rs`: `Member`, `serve_session`, `unspelled` | `src/net/control/mod.rs` |
| `romevi-server/src/lib.rs`: `signed_in`, `join` | `src/net/control/join.rs` |
| `romevi-server/src/lib.rs`: `resume`, `resume_token`, `seat_by_token` | `src/net/control/resume.rs` |
| `romevi-server/src/lib.rs`: `serve_requests`, `take_push`, `holds_seat`, `request`, `acts_for`, `request_for`, `state`, `encode_state`, `own_packet` | `src/net/control/requests.rs` |
| `romevi-server/src/lib.rs`: `serve_listen`, `serve_pushes`, `push_world`, `WorldSent`, `CLOCK_EVERY` | `src/net/push.rs` |
| `romevi-server/src/lib.rs`: `serve_files`, `files_request`, `blob`, `FilesAnswer`, `FilesOpen` | `src/net/files.rs` |
| `romevi-server/src/lib.rs`: `Load` | `src/net/load.rs` |
| `romevi-server/src/lib.rs`: `MAX_SYNC` | `src/datagrams.rs`, then `src/net/datagrams.rs` |
| `romevi-server/src/lib.rs`: `key_matches` | `src/token.rs` |
| `romevi-server/src/lobby_tests.rs`, `quic_tests.rs`, `stream_tests.rs` | `src/net/tests/lobby.rs`, `quic.rs`, `stream.rs` |
| `romevi-server/src/console.rs`: `Catalog`, `ResourceState`, `State` | `src/app/catalog.rs` (still `romevi_server::console::{Catalog, ResourceState, State}`) |
| `romevi-server/src/world.rs` | `src/world/service.rs` (`crate::world::{Service, Settings, now}` re-exported) |
| `romevi-server/src/resources/host.rs`: `Outgoing` | `src/world/decisions.rs` |
| `romevi-server/src/referee.rs`: `Decisions` | `src/world/decisions.rs` |
| `romevi-server/src/buckets.rs`: `Routing`, `Bucket`, `Clock`, `Lockdown`, `Sky`, `Place` and the clock's constants | `src/world/routing.rs` (`Sky` sits with the routing that uses it, not in `world/buckets/`); their three pure tests `src/world/routing/tests.rs` |
| `romevi-server/src/streets.rs`: `Limits` | `src/entities/limits.rs` (then `src/world/entities/limits.rs`) |
| `romevi-server/src/entities.rs`: `Lifetimes` | `src/entities/limits.rs` (then `src/world/entities/limits.rs`) |
| `romevi-server/src/entities.rs`: module documentation, the constants | `src/world/entities/mod.rs` |
| `romevi-server/src/entities.rs`: `Orphan`, `Origin`, `Refusal`, `Removal`, `Life`, `Pickup`, `Entity`, `Happening`, `is_ped`, `holder` | `src/world/entities/entity.rs` |
| `romevi-server/src/entities.rs`: `Registry`, `newer` and the registry's own methods (`create`, `create_with`, `change`, `remove`, `index`, ...) | `src/world/entities/registry.rs` |
| `romevi-server/src/entities.rs`: `Sat`, `Occupant`, `Registry::{sit_ped, seat_of, sit, may_sit, leave, observe}` | `src/world/entities/seats.rs` |
| `romevi-server/src/entities.rs`: `Load`, `Registry::{simulated_by, hand, report, destroyed, wreck_reported, choose}` | `src/world/entities/simulate.rs` |
| `romevi-server/src/entities.rs`: `Presence`, `Registry::{due, maintain, take_out}` | `src/world/entities/upkeep.rs` |
| `romevi-server/src/entities.rs`: `Placed`, `Nearby`, `cell_of`, `cell`, `distance`, `Registry::{in_cell, near}` | `src/world/entities/grid.rs` |
| `romevi-server/src/entities/limits.rs`, `entities/tests.rs` | `src/world/entities/limits.rs`, `src/world/entities/tests.rs` |
| `romevi-server/src/views.rs`: module documentation, the radii constants | `src/world/views/mod.rs` |
| `romevi-server/src/views.rs`: `radii`, `budget` | `src/world/views/budget.rs` |
| `romevi-server/src/views.rs`: `Candidate`, `candidates` | `src/world/views/candidates.rs` |
| `romevi-server/src/views.rs`: `Viewer`, `Header`, `distance` | `src/world/views/viewer.rs` |
| `romevi-server/src/views.rs`: `mod tests` | `src/world/views/tests.rs` |
| `romevi-server/src/validate.rs` | `src/world/motion.rs` |
| `romevi-server/src/fights.rs`: module documentation, the constants | `src/world/fights/mod.rs` |
| `romevi-server/src/fights.rs`: `History` | `src/world/fights/history.rs` |
| `romevi-server/src/fights.rs`: `Death`, `Standing` | `src/world/fights/standing.rs` |
| `romevi-server/src/fights.rs`: `Zone`, `Owners`, `Owned`, `Rules` | `src/world/fights/rules.rs` |
| `romevi-server/src/fights.rs`: `Refusal`, `Fighter`, `distance`, `rewound`, `Shot`, `judge` | `src/world/fights/shot.rs` |
| `romevi-server/src/fights.rs`: `mod tests` | `src/world/fights/tests.rs` |
| `romevi-server/src/fights/weapons.rs` | `src/world/fights/weapons.rs` |
| `romevi-server/src/referee.rs`: `DAMAGE`, `REFUSED`, `PLAYER_DAMAGED`, `PLAYER_DIED`, `part`, `died` (and their two tests) | `src/world/fights/orders.rs` |
| `romevi-server/src/referee.rs`: `Hub::{rewind_window, shot, judge_shot, set_player_health, reported_death}`, `watchers` | `World::{shot, set_player_health, reported_death}`, `watchers` in `src/world/rules/fights.rs` (`judge_shot` is `World::verdict`); `rewind_window` in `src/app/settings.rs`; the server tests `src/app/tests/fights.rs` |
| `romevi-server/src/referee.rs`: `Hub::send` | `Hub::dispatch` (`src/app/dispatch.rs`) |
| `romevi-server/src/blasts.rs`: module documentation, the constants, `distance`, `finite`, `path_distance` | `src/world/blasts/mod.rs` |
| `romevi-server/src/blasts.rs`: `Zone`, `Owned`, `Rules` | `src/world/blasts/rules.rs` |
| `romevi-server/src/blasts.rs`: `Flight`, `Fire`, `Burn`, `Exposure`, `Book` and its book-keeping | `src/world/blasts/book.rs` |
| `romevi-server/src/blasts.rs`: `Book::{claim, judge_explosion, judge_launch, expire_flights, judge_fire}` | `src/world/blasts/claims.rs` |
| `romevi-server/src/blasts/kinds.rs` | `src/world/blasts/kinds.rs` |
| `romevi-server/src/blasts/orders.rs`: `EXPLOSION`, `PROJECTILE`, `FIRE`, `REFUSED`, `id_or_zero`, `id_or_null`, `event`, `refuse` | `src/world/blasts/orders.rs` |
| `romevi-server/src/blasts/orders.rs`: `Boom`, `Moment`, `vehicle_claim`, the hub's checks of a claimer | `src/world/rules/blasts/mod.rs` (`Moment` is `Timing`; `World` methods) |
| `romevi-server/src/blasts/orders.rs`: `Hub::{blast_claim, explosion_claim, launch_claim, fire_claim, burning_claim, hooks_said}` | `World` methods in `src/world/rules/blasts/claims.rs` |
| `romevi-server/src/blasts/orders.rs`: `Hub::{fire_orders, explode, blast_harm, blast_order, exposure}` | `World` methods in `src/world/rules/blasts/effects.rs`; `blast_timing` in `src/app/settings.rs` |
| `romevi-server/src/blasts/tests.rs` | the book's tests `src/world/blasts/tests.rs`; the server tests `src/app/tests/blasts.rs` |
| `romevi-server/src/driving.rs`: module documentation, the event names | `src/world/vehicles/mod.rs` |
| `romevi-server/src/driving.rs`: `model_value`, `event`, `seat_order`, `entered` | `src/world/vehicles/events.rs` |
| `romevi-server/src/driving.rs`: `Pending`, `Pending::{player, connection}` | `src/world/vehicles/pending.rs` |
| `romevi-server/src/driving.rs`: `told` | `src/world/rules/happenings.rs` |
| `romevi-server/src/driving.rs`: `Hub::{in_world, seconds, lifetimes, presences, maintain_entities, member_at}` | `World` methods in `src/world/rules/vehicles/mod.rs`; `seconds`, `lifetimes` in `src/app/settings.rs` |
| `romevi-server/src/driving.rs`: `Pending::{event, refused}`, `Hub::{check, propose, ask_seat, ask, settle, apply, left_vehicle}` | `World` methods in `src/world/rules/vehicles/proposals.rs`; the resources asked first in `src/app/questions.rs` |
| `romevi-server/src/driving.rs`: what resources do with entities (`Hub::{create_vehicle, delete_entity, ...}`) | `World` methods in `src/world/rules/vehicles/resources.rs`; the script API's calls in `src/app/entities.rs` |
| `romevi-server/src/driving/tests.rs` | `src/app/tests/vehicles.rs` |
| `romevi-server/src/npcs.rs`: module documentation, the event names and limits | `src/world/peds/mod.rs` |
| `romevi-server/src/npcs.rs`: `Relations` | `src/world/peds/relations.rs` |
| `romevi-server/src/npcs.rs`: `shoot`, `fighter`, `invincible`, `Blow`, `source`, `died_event`, `credited` | `src/world/peds/damage.rs` |
| `romevi-server/src/npcs.rs`: `created`, `left_vehicle` | `src/world/peds/events.rs` |
| `romevi-server/src/npcs.rs`: `watchers`, `hurt`, the `impl Hub` (creation, tasks, health, relationship groups) | `World` methods in `src/world/rules/peds.rs` (`ped_watchers`, `hurt_ped`); `resource_limits` in `src/app/settings.rs` |
| `romevi-server/src/npcs/tests.rs` | `src/app/tests/peds.rs` |
| `romevi-server/src/props.rs`: module documentation | `src/world/objects/mod.rs` |
| `romevi-server/src/props.rs`: the pickups' events and limits, `answer`, `respawned` | `src/world/objects/pickups.rs` |
| `romevi-server/src/props.rs`: `may_take`, `taken`, the `impl Hub` (objects, doors, pickups) | `World` methods in `src/world/rules/objects.rs` |
| `romevi-server/src/props/tests.rs` | `src/app/tests/objects.rs` |
| `romevi-server/src/streets/tests.rs`: the tests over loopback | `src/streets/server_tests.rs` (then `src/app/tests/streets.rs`) |
| `romevi-server/src/streets.rs`: module documentation, the constants, `relevant`, `populate_event` | `src/world/streets/mod.rs` |
| `romevi-server/src/streets.rs`: `Cells`, `reach`, `cells_within` | `src/world/streets/cells.rs` |
| `romevi-server/src/streets.rs`: `Answer`, `settle`, `settle_one` and its steps, `appearance_of`, `appearances`, `Asked`, `with_their_cars` | `src/world/streets/settle.rs` |
| `romevi-server/src/streets.rs`: the `impl Hub` (models kept out, limits, proposals, appearances) | `World` methods in `src/world/rules/streets.rs`; `street_limits` in `src/app/settings.rs`; the proposals' questions in `src/app/questions.rs` |
| `romevi-server/src/streets/tests.rs`: the registry's tests | `src/world/streets/tests.rs` |
| `romevi-server/src/streets/server_tests.rs` | `src/app/tests/streets.rs` |
| `romevi-server/src/streets/load.rs` | `src/app/tests/streets_load.rs` |
| `romevi-server/src/buckets.rs`: module documentation, `DEFAULT_IDLE`, `ZERO_FOLLOWS` | `src/world/buckets/mod.rs` |
| `romevi-server/src/buckets.rs`: the `impl Hub` (players and entities moved, a bucket's settings, a bucket closed) | `World` methods in `src/world/rules/buckets.rs`; the hub's calls with bucket 0's sky `src/app/buckets.rs`; `bucket_idle` in `src/app/settings.rs` |
| `romevi-server/src/buckets/tests.rs` | `src/app/buckets/tests.rs` |
| `romevi-server/src/ui.rs`: module documentation, the constants | `src/world/gameui/mod.rs` |
| `romevi-server/src/ui.rs`: `PlayerView`, `EntityView`, `View`, `distance`, `plus`, `target_position` | `src/world/gameui/view.rs` |
| `romevi-server/src/ui.rs`: `PlayerUi`, `Fired`, `DIALOG_ANSWERED`, `Refused`, `Registry` and its book-keeping, the players and resources coming and going, `maintain` | `src/world/gameui/registry.rs` |
| `romevi-server/src/ui.rs`: `Spec`, `Entry`, `Registry::{create, exists, update, enable_for, delete, position_of, shown_to, used, stream}` | `src/world/gameui/interactions.rs` |
| `romevi-server/src/ui.rs`: `Anchor`, `OpenMenu`, the menus' `Registry` methods, `maintain_menu`, `clean_rows` | `src/world/gameui/menus.rs` |
| `romevi-server/src/ui.rs`: `OpenDialog`, `Registry::{ask, answered, close_dialog}` | `src/world/gameui/dialogs.rs` |
| `romevi-server/src/ui.rs`: `Registry::{notify, clear_notices, objective}` | `src/world/gameui/notices.rs` |
| `romevi-server/src/ui/tests.rs` | `src/world/gameui/tests.rs` |
| `romevi-server/src/money.rs`: module documentation, `MAX`, `account_key`, `Proposal`, `dollars` | `src/world/money/mod.rs` |
| `romevi-server/src/money.rs`: `Purse`, `Cause`, `Balances`, `Change`, `Refusal`, `Changed` | `src/world/money/balances.rs` |
| `romevi-server/src/money.rs`: `Settings` | `src/world/money/settings.rs` |
| `romevi-server/src/money.rs`: `WAITING`, `now`, `Store`, `insert`, `storage` | `src/app/money/store.rs` |
| `romevi-server/src/money.rs`: the `impl Hub` (`money`, `money_settings`, `money_seen`, `money_proposed`, `settle_money`) | `src/app/money/mod.rs` |
| `romevi-server/src/money.rs`: `command` | `src/app/money/command.rs` |
| `romevi-server/src/money/tests.rs` | `src/app/money/tests.rs` |
| `romevi-server/src/features.rs` | `src/world/features.rs` |
| `romevi-server/src/app/hub.rs`: the fields `rules`, `blasts`, `relations`, `street_models` (each its own lock) | `World::{fight_rules, blasts, relations, street_models}`, under the world's one lock |
| `romevi-server/src/app/hub.rs`: the field `world` (the world database) | `Hub::world_store`; `Hub::world` is the world's lock |
| `romevi-server/src/config.rs` (module doc, `Settings`, `initialize`, `load`, `listen`) | `src/config/mod.rs` |
| `romevi-server/src/config.rs` (the limits, `Settings::{directive, file, lines, start, permission, block_name}`, `endpoint`) | `src/config/reader.rs` |
| `romevi-server/src/config.rs` (`moved_to_portal`) | `src/config/retired.rs` |
| `romevi-server/src/config.rs` (tests) | `src/config/tests.rs` |
| `romevi-server/src/console.rs` (module doc, `Quit`, `Flow`, the `impl Server`, `Handle`, `plain`, `restore_terminal`) | `src/console/mod.rs` |
| `romevi-server/src/console.rs` (the colours, `paint`, `say`, `fail`, `done`, `heading`) | `src/console/paint.rs` |
| `romevi-server/src/console.rs` (`spec_of`, `execute`, `forward`, `player_here`, `command_names`, `closest`, `distance`) | `src/console/exec.rs` |
| `romevi-server/src/console.rs` (`Builtin`, `builtins`, `builtin`, `run`) | `src/console/commands/mod.rs` |
| `romevi-server/src/console.rs` (`help`, `status`, `verbosity`, `exec`, `START_ONLY`) | `src/console/commands/server.rs` |
| `romevi-server/src/console.rs` (`players`, `admins`, `admin`) | `src/console/commands/players.rs` |
| `romevi-server/src/console.rs` (`permission`, `list_aces`, `list_principals`, `test_ace`) | `src/console/commands/permissions.rs` |
| `romevi-server/src/console.rs` (`resources`) | `src/console/commands/resources.rs` |
| `romevi-server/src/console.rs` (`RESTART_SETTINGS`, `hostname`, `slots`, `voice`, `set`, `unset`, `shown`) | `src/console/commands/settings.rs` |
| `romevi-server/src/console.rs` (tests) | `src/console/tests.rs` |
| `romevi-server/src/config/values.rs`: `Takes`, `check_world_setting` | `src/config/registry.rs` (`config::Takes`, `Setting::check`) |
| `romevi-server/src/config/values.rs`: `WORLD_SETTINGS`, `world_setting` | each owner's `SETTINGS` (`world/service.rs`, `world/fights`, `world/entities` (`LIFETIME_SETTINGS`, `LIMIT_SETTINGS`), `world/buckets`, `world/streets`, `world/features.rs`, `world/money/settings.rs`, `world/gameui`), listed once in `src/world/settings.rs` (`world::SETTINGS`, `world::default_of`) |
| `romevi-server/src/config/values.rs` (the retired names in `setting`), `config/retired.rs` `moved_to_portal` | `src/config/retired.rs` (`COMMANDS`, `SETTINGS`: each with its note or refusal) |
| `romevi-server/src/console/commands/mod.rs`: `builtins` (one 431-line list), `param`, `choice`, `spec` | the five `TABLE`s in `src/console/commands/{server,players,permissions,resources,settings}.rs` of `config::Command`; `console::REGISTRY` puts them in the one table with `config::registry::START` and `app::SETTINGS` |
| `romevi-server/src/console/commands/{server,settings}.rs`: `START_ONLY`, `RESTART_SETTINGS` | `When::Start` on the commands and settings of `console::REGISTRY` |
| `romevi-server/src/resources/catalog.rs`: `is_category` | `src/config/values.rs` (still `crate::resources::catalog::is_category`) |
| `romevi-server/src/surface.rs`: `world_setting_default` (a match) | `world::default_of`, from each setting's `default` |
| `romevi-api/src/facts.rs`: `match_arms` (read `fn directive(` and `fn setting(` from the source) | `romevi_server::reference::{directives, server_settings}` |
| `romevi-server/src/auth.rs`, `auth/portal.rs` | `src/identity/auth/mod.rs`, `src/identity/auth/portal.rs` (`romevi_server::identity::auth`) |
| `romevi-server/src/ticket.rs`, `token.rs`, `names.rs`, `moderation.rs` | `src/identity/ticket.rs`, `token.rs`, `names.rs`, `moderation.rs` (`romevi_server::identity::{ticket, names}`) |
| `romevi-server/src/launcher.rs` (`Lease`, `Registry`, `Owner`, `LIFE`, `MAX_LEASES`, `TOKEN_FORM`) | `src/identity/launcher/leases.rs` |
| `romevi-server/src/launcher.rs` (`Stream`, `impl Hub`, `MAX_REQUEST`, `ttl_ms`, `banned`) | `src/identity/launcher/stream.rs`, then `src/net/launcher.rs` |
| `romevi-server/src/launcher.rs` (`seal`, `random`, `hex`, `decode`, `digit`, `MAX_HEX`) | `src/identity/launcher/seal.rs` |
| `romevi-server/src/launcher.rs` (tests) | `src/identity/launcher/tests.rs` |
| `romevi-server/src/portal.rs` (`PortalError`, `Report`, `AssignedAsset`, `Portal`, `reply`, `refusal`, `unexpected`, `instance_id`, `hex`, `loopback`, `MAX_REPLY`, `MAX_PACKAGE`) | `src/portal/client.rs` |
| `romevi-server/src/portal.rs` (`Lease`, `lease`, `open_lease`, `Server::keep_lease`) | `src/portal/lease.rs` |
| `romevi-server/src/portal.rs` (`load_assets`, `unpack`, `MAX_ASSET_FILES`) | `src/portal/assets.rs` |
| `romevi-server/src/portal.rs` (`Server::ask_profiles_of`) | `src/portal/profiles.rs` |
| `romevi-server/src/portal.rs` (tests) | `src/portal/tests.rs` |
| `romevi-server/src/profiles.rs` | `src/portal/profiles.rs` (it uses `portal/client.rs`; the `portal <-> profiles` cycle is gone) |
| `romevi-server/src/accounts.rs` | `src/store/accounts.rs` (`romevi_server::store::accounts`) |
| `romevi-server/src/accounts/moderation.rs` (bans, `Reason`) | `src/store/bans.rs` |
| `romevi-server/src/bin/romevi-server.rs` (`main`) | `src/bin/romevi-server/main.rs` (the `[[bin]]` keeps its name) |
| `romevi-server/src/bin/romevi-server.rs` (`Cli`, `Command`, `ServeOptions`, `ACCOUNTS`, tests) | `src/bin/romevi-server/cli.rs` |
| `romevi-server/src/bin/romevi-server.rs` (`serve`, `Shutdown`, `find_config`, `DEFAULT_NAME`) | `src/bin/romevi-server/serve.rs`; `Shutdown` and `STOP_RESOURCES_WITHIN` then `src/bin/romevi-server/shutdown.rs` |
| `romevi-server/src/bin/romevi-server.rs` (`open_accounts`, `server_identity`) | `src/bin/romevi-server/keys.rs` |
| `romevi-server/src/bin/romevi-server.rs` (`inspect`) | `src/bin/romevi-server/inspect.rs` |
| `romevi-server/src/world/service.rs`: `Service::open` (the world file) | `src/store/world.rs` (`store::world::open`, `Stored`); `world::Service::new` checks what it read |
| `romevi-server/src/resources/storage.rs` (`open`, `run`, `statement`, `query`, `deadline`, the database's limits) | `src/store/scripts.rs`; the Lua side (`install`, `primitives`, `parameter`, `values`, `to_lua`, `locked`) stays |
| `romevi-server/src/resources.rs` (`Request`, `Service`, `send_within`, `QUEUE`, `ANSWER_WITHIN`, `RETRY`) | `src/resources/service.rs` (`crate::resources::Service`) |
| `romevi-server/src/resources.rs` (`run`, `handle`, `seated`, `PUBLISH_EVERY`, `TICK_BUDGET`, `WAIT`, `MAX_REQUESTS`) | `src/resources/thread.rs` |
| `romevi-server/src/resources.rs` (`Server::{set_resource_list, set_resources_with_assets, resource_console_from}`) | `src/resources/start.rs` |
| `romevi-server/src/resources.rs` (`synchronize_connections`, `apply`, `enter`, `publish`, `script_players`) | `src/resources/exchange.rs` |
| `romevi-server/src/resources.rs` (`try_resources`, `surface`) | `src/resources/probe.rs` |
| `romevi-server/src/resources/host.rs` (`Host`, `WorldAction`, the constants) | `src/resources/host/mod.rs` |
| `romevi-server/src/resources/host.rs` (`Host::{with_starts, with_world, with_assets, start_loaded, stop_all, states, refresh, start_many, running_names, running, stop_one, start_one, flag, stopped}`, `warn_duplicates`, `describe`) | `src/resources/host/lifecycle.rs` |
| `romevi-server/src/resources/host.rs` (`Host::{players, connection, in_world, name, enqueue, entered, street_heard, street, lifecycle, drop_player, spawn, money_changes, money_asked, reply}`) | `src/resources/host/players.rs` |
| `romevi-server/src/resources/host.rs` (`Host::{frame, pull}`) | `src/resources/host/frames.rs` |
| `romevi-server/src/resources/host.rs` (`Host::{push, send}`) | `src/resources/host/packets.rs` |
| `romevi-server/src/resources/host.rs` (`Host::{has_page, publish_pages, bundle}`) | `src/resources/host/pages.rs` |
| `romevi-server/src/resources/host.rs` (`Host::{ui_refresh, ui_report, ui_outgoing, ui_maintain}`) | `src/resources/host/gameui.rs` |
| `romevi-server/src/resources/host.rs` (`Host::{listen, flush, flush_to}`) | `src/resources/host/flush.rs` |
| `romevi-server/src/resources/host.rs` (`Host::{outgoing, log_errors, carry}`) | `src/resources/host/outbound.rs` |
| `romevi-server/src/resources/host.rs` (`Host::{console, category, decision, player_command, money_command, resource_command, moderate}`, `command_object`) | `src/resources/host/commands.rs` |
| `romevi-server/src/resources/host.rs` (`Host::{publish_presence, presence}`) | `src/resources/host/presence.rs` |
| `romevi-server/src/resources/buckets.rs`, `buckets/tests.rs` | `src/resources/api/bucket.rs`, `api/bucket/tests.rs` |
| `romevi-server/src/resources/storage.rs`, `storage/tests.rs` | `src/resources/api/storage.rs` (`sql` and `sqlTransaction` then `api/database.rs`), `api/storage/tests.rs` |
| `romevi-server/src/resources/players.rs`, `players/{tests,money_tests,seat_tests,start_tests}.rs` | `src/resources/api/player.rs`, `api/player/*` |
| `romevi-server/src/resources/entity_api.rs` (`server`, `entity`, `flag`, `word`, `Answer`, `answer`, `GONE`, `id_of`, `kind_word`, `read`, `living_ped`, `set`, `install`, `common`) | `src/resources/api/entity.rs` |
| `romevi-server/src/resources/entity_api.rs` (`vehicles`) | `src/resources/api/vehicle.rs` |
| `romevi-server/src/resources/entity_api.rs` (`peds`, `tasks`) | `src/resources/api/ped.rs` |
| `romevi-server/src/resources/entity_api.rs` (`objects`) | `src/resources/api/object.rs` (pickups `api/pickup.rs`, doors `api/door.rs`) |
| `romevi-server/src/resources/entity_api.rs` (`groups`) | `src/resources/api/relationshipgroup.rs` |
| `romevi-server/src/resources/entity_api.rs` (`EntityHooks`, `static_kind`) | `src/resources/hooks.rs` |
| `romevi-server/src/resources/entity_tests.rs` | `src/resources/api/entity/tests.rs` |
| `romevi-server/src/resources/ui_api.rs` (`UiState`, `Ui`, `lock`, `Live`, `refresh`, `limits`, `answer`, `done`, `install`, `with`) | `src/resources/gameui.rs` |
| `romevi-server/src/resources/ui_api.rs` (`SpecIn`, `AtIn`, `list`, `spec`, `primitives`) | `src/resources/api/interaction.rs` (menus, dialogs, notices then `api/{menu,dialog,notice}.rs`) |
| `romevi-server/src/resources/ui_tests.rs` | `src/resources/gameui/tests.rs` |
| `romevi-server/src/resources/hooks.rs` (`EntityHooks::translate`, a 139-line match on event names) | `Notice::read` (the event read once, by the world's constants) and `EntityHooks::{translate, lifetime, vehicle, ped}` in the same file |
| `romevi-server/src/resources/tests.rs` (`Fixture`, `grant`, `SEEN`, `seen`, `seen_named`, `player`, `game_frame`) | stays: what the resources' tests share |
| `romevi-server/src/resources/tests.rs` (the tests) | by subject: `src/resources/host/{lifecycle,commands,presence,players,frames,outbound}_tests.rs`, `src/resources/api/{vehicle,streets,ped,database}/tests.rs`, `api/player/health_tests.rs`, `api/bucket/calls_tests.rs`, `src/resources/thread_tests.rs` |
| `romevi-server/src/surface.rs` (the typed tables and probes the reference reads) | `src/reference.rs` (`romevi_server::reference`) |
| `romevi-server/src/world/streets/cells.rs` (`Cells`), `world/streets/mod.rs` (`POPULATE_RADIUS`, `KEEP_RADIUS`, `GRACE`, `relevant`) | `src/world/entities/cells.rs`: the registry keeps who populates each cell and its upkeep reads the grace, so they sit below the streets |
| `romevi-server/src/portal/lease.rs` (`Server::keep_lease`), `portal/profiles.rs` (`Server::ask_profiles_of`) | `src/app/portal.rs`: the workers a running server keeps; `portal` holds the calls and no longer names `Server` |
| `romevi-server/src/console/mod.rs` (`restore_terminal`) | `src/log.rs` (`console::restore_terminal` stays, re-exported), so the lease's worker needs no console |
| `romevi-server/src/identity/moderation.rs` (`Hub::{moderate, ban_seat, lift_ban}`, `held`, `now`) | `src/app/moderation.rs`; parsing a command stays in `identity/moderation.rs` |
| `romevi-server/src/identity/launcher/stream.rs` (a launcher's lease stream, served by the hub) | `src/net/launcher.rs`; the leases and the seal stay in `identity/launcher/` |
| `romevi-server/src/console/editor.rs` (`Typing`, `typing`, `param_index`, `matches`, `Complete`, `values`, and the test of the typed word) | `src/console/complete.rs` |
| `romevi-server/src/resources/catalog.rs` (`CATEGORY_DEPTH`, `Index`) | `src/resources/catalog/index.rs` |
| `romevi-server/src/resources/catalog.rs` (`Folders`, `Source`, `load_ui`, `walk`, `read`, `read_limited`, and their test) | `src/resources/catalog/files.rs` |
| `romevi-server/src/datagrams.rs`, `src/datagrams/tests.rs` | `src/net/datagrams.rs`, `src/net/datagrams/tests.rs` |
| `romevi-server/src/discovery.rs` (`romevi_server::discovery`, which named no item: the `Server` and `Hub` methods stay as they are) | `src/net/discovery.rs` |
| `romevi-server/src/voice.rs`, `src/voice/relay.rs`, `src/voice/relay/tests.rs`, `src/voice/stream_tests.rs` | `src/net/voice.rs`, `src/net/voice/...` |
| `romevi-api/src/facts.rs`: `event_names`, `literals`, `without_tests`, `source` (event names scanned out of every `.rs` of the server and the runtime) | removed in protocol 19: the reference has no events (schema 3). The lists that replaced the scan for a while (`romevi_server::reference::events`, `world::EVENTS`, `resources::EVENTS`, `romevi_script::reference::EVENTS`) and the scan's test went with them; the in-game built-ins stay in `romevi_script::ingame::BUILT_IN` |
| `romevi-api`: `romevi_script::surface::{ClassRecord, Global, in_game, in_game_records, baseline_server, baseline_game}`, `romevi_script::manifest::KEYS` | `romevi_script::reference` (`MANIFEST_KEYS` and the probes re-exported; `EVENTS` gone in protocol 19) |
| `romevi-session/src/lib.rs` (`PlayerId`, `Player`) | `romevi-session/src/ids.rs` |
| `romevi-session/src/lib.rs` (`Error`) | `romevi-session/src/error.rs` |
| `romevi-session/src/lib.rs` (`DEFAULT_ADDRESS`, `FRAME_LIMIT`, `MAX_PLAYERS`, `PLAYER_FLOOR`, `PLAYER_CEILING`, `ROSTER_LIMIT`, `FREE_ROAM_WITHIN`, `FREE_ROAM`, `RECONNECT_WINDOW`, `CONNECT_TIMEOUT`, `FRAME_TIMEOUT`, `MODE`, `PLAYER_ROLE`, `MAX_DATA`) | `romevi-session/src/limits.rs` |
| `romevi-session/src/lib.rs` (`validate_name`, `validate_ticket`, `validate_key`, `key_word`, `check_lease`, `check_token`, `parse_field`) | `romevi-session/src/validate.rs` |
| `romevi-session/src/lib.rs` (`Connection`, `connect`, `control`, `parse_joined`, joining and resuming) | `romevi-session/src/control/join.rs` |
| `romevi-session/src/lib.rs` (`ask`, `acknowledged`, the streams, `PUSH`, `LOADED`) | `romevi-session/src/control/requests.rs` |
| `romevi-session/src/lib.rs` (`Snapshot`, `parse_snapshot`, `Connection::snapshot`) | `romevi-session/src/control/roster.rs` |
| `romevi-session/src/lib.rs` (`Update`, `Deltas`, `Connection::synchronize*`) | `romevi-session/src/control/sync.rs` |
| `romevi-session/src/state.rs` (`part`, `entity_part`, the limits) | `romevi-session/src/state/mod.rs` |
| `romevi-session/src/state.rs` (`Packed*`, `Writer`, `Reader`) | `romevi-session/src/state/packed.rs` |
| `romevi-session/src/state.rs` (bodies, entity entries, `entity_changed`, `entity_entry_size`) | `romevi-session/src/state/entities.rs` |
| `romevi-session/src/state.rs` (`write_sample`, `read_sample`, `Baselines`) | `romevi-session/src/state/delta.rs` |
| `romevi-session/src/state.rs` (`Sync`) | `romevi-session/src/state/sync.rs` |
| `romevi-session/src/state.rs` (`View`, `Seen`, `MAX_VIEW`) | `romevi-session/src/state/view.rs` |
| `romevi-session/src/packet.rs` (`Function`, `Keys`, `Page`) | `romevi-session/src/packet/page.rs` |
| `romevi-session/src/packet.rs` (`lines`, `encode`, `decode`) | `romevi-session/src/packet/codec.rs` |
| `romevi-session/src/packet.rs` (`ToClient`) | `romevi-session/src/packet/to_client.rs` |
| `romevi-session/src/packet.rs` (`ToServer`, `Appearance`, `Ambient`, `Hit`) | `romevi-session/src/packet/to_server.rs` |
| `romevi-session/src/natives.rs` (`Kind`, `Pointee`, `Parameter`, `Native`) | `romevi-session/src/natives/kinds.rs` |
| `romevi-session/src/natives.rs` (`Table`, `Domain`, `domain_name`, `table`) | `romevi-session/src/natives/table.rs` |
| `romevi-session/src/natives.rs` (`Table::{no_domain, callable, find}`, `squash`, `distance`) | `romevi-session/src/natives/search.rs` |
| `romevi-session/src/natives.rs` (`joaat`, `model_key`) | `romevi-session/src/natives/hash.rs` |
| `romevi-session/src/natives.rs` (`prepare`, `prepare_exact`, `model`, `MAX_TEXT`) | `romevi-session/src/natives/prepare.rs` |
| `romevi-session/src/natives.rs` (`Call`, `marshal`, `Failure`, `CALL_CELLS`, `RESULT_CELLS`) | `romevi-session/src/natives/call.rs` |
| `romevi-session/src/natives.rs` (`resolve_entities`, `resolve_handles`, `resolve_arguments`, `reserved`, `ARG_*`, `PLAYER`) | `romevi-session/src/native_args.rs` (`romevi_session::natives::*` kept) |
| `romevi-session/src/natives/{kinds,table,search,hash,prepare,call,scratch}.rs`, `call_tests.rs`, `table_tests.rs` | `romevi-natives/src/` with the same names; `natives/mod.rs` is `romevi-natives/src/lib.rs` (`romevi_session::natives::X` is `romevi_natives::X`) |
| `romevi_session::natives::{resolve_entities, resolve_handles, resolve_arguments, reserved, ARG_ENTITY, ARG_PLAYER, ARG_HANDLE, PLAYER}` | `romevi_session::native_args::*` (where they were defined; the session no longer has a `natives` module) |
| `romevi-session/src/native_args.rs` (`shared_entity`, `player_of`, crate-private) | the same file, public: `romevi_natives::prepare` reads an entity argument with them |
| `romevi-session/data/natives.tsv`, `data/natives/examples/**` | `romevi-natives/data/natives.tsv`, `data/natives/examples/**` (CC BY 4.0 and MIT, as before) |
| `romevi-session/tests/flat_memory.rs` | `romevi-natives/tests/flat_memory.rs` |
| `romevi-session/src/shared_world.rs` (`HELD`, `clear`, `current`, `receive`) | `romevi-client/src/platform/shared_world.rs` (`crate::platform::shared_world::*`); the session keeps the `Environment` types and `WORLD`, now public |
| `romevi-session/src/features.rs` (`FEATURES`, `held`, `clear`, `current`, `receive`) | `romevi-client/src/platform/features.rs` (`crate::platform::features::*`); the session keeps the types |
| `impl Duplex for romevi_quic::Stream` (`romevi-session/src/wire.rs`) | `romevi_link::Stream`, a newtype over the QUIC stream (`romevi-link/src/stream.rs`); `Wire` and `Files` have no default stream type any more |
| `From<io::Error> for Error` reading a QUIC `Reason`, `From<Reason> for Error` (`romevi-session/src/error.rs`) | `romevi-link/src/error.rs` (`transport`, `closed`): the kind travels inside the `io::Error`; the session's `From<io::Error>` reads it with `downcast` |
| `romevi-session/src/control/join.rs` (`Connection`, joining and resuming) | `romevi-link/src/connection/mod.rs` (`romevi_link::Connection`) |
| `romevi-session/src/control/join.rs` (`connect`, `control`) | `romevi-link/src/connect.rs` (`romevi_link::connect`) |
| `romevi-session/src/control/join.rs` (`parse_joined`) | the same file, public (`romevi_session::parse_joined`) |
| `romevi-session/src/control/requests.rs`, `control/roster.rs` (`Connection::snapshot`) | `romevi-link/src/connection/requests.rs` |
| `romevi-session/src/control/sync.rs` (`Connection::synchronize*`, `SYNC_AGAIN`, `SYNC_RETRY`) | `romevi-link/src/connection/sync.rs`; `Deltas` stays, public (`romevi_session::Deltas`) |
| `romevi-session/src/resource/requests.rs` (`Connection::{resources, send_event}`) | `romevi-link/src/connection/resources.rs`; `running` stays, public |
| `romevi-session/src/push.rs` (`Listener`, `Shared`, their tests) | `romevi-link/src/push.rs` (`romevi_link::Listener`); `Pushed` and `read` (now public) stay |
| `romevi-session/src/files.rs` (`FilesLink`, the tests) | `romevi-link/src/files.rs` (`romevi_link::FilesLink`); `Files` stays |
| `romevi-session/src/discovery.rs` (`exchange`, `READ_BUFFER`) | `romevi-link/src/discovery.rs` (`romevi_link::discovery::exchange`); the line check of the test there is `a_line_that_is_not_one_line_is_refused_before_connecting` |
| `romevi-session/src/inspect.rs` | `romevi-link/src/inspect.rs` (`romevi_link::inspect`) |
| `romevi-session/src/memory.rs` | `romevi-link/src/memory.rs` (`romevi_link::memory`) |
| `romevi-session/src/resource/ui_cache.rs` | `romevi-link/src/nui_cache.rs` (`romevi_link::nui_cache`) |
| `romevi-session/src/wire.rs` (tests) | `romevi-link/src/wire_tests.rs` |
| `romevi-session/src/datagram.rs` (`a_nine_part_view_over_a_lossy_link_is_whole_or_skipped_and_never_older`) | `romevi-link/src/datagram_tests.rs`; `Lane` and its methods are public |
| `romevi_session::{quic, Connection, connect, inspect, Listener, FilesLink, memory, Stream}` | `romevi_link::*` with the same names |
| `romevi_session::{CONNECT_TIMEOUT, FRAME_TIMEOUT, key_word, check_lease, check_token}` (crate-private) | the same paths, public |
| `romevi-quic/src/endpoint.rs` (module doc, the constants, `Endpoint`, `Owner`, `lock`, `deadline_passed`) | `romevi-quic/src/endpoint/mod.rs` |
| `romevi-quic/src/endpoint.rs` (`Shared`, `Command`, `Slot`, `Entry`, `PerIp`, `Blocked`, `State`, `State::{entry, touch, mark, close, remove}`) | `romevi-quic/src/endpoint/state.rs` |
| `romevi-quic/src/endpoint.rs` (`Endpoint::{server, server_on, client, client_for, client_on, start, shared}`, `run`) | `romevi-quic/src/endpoint/start.rs` |
| `romevi-quic/src/endpoint.rs` (`Endpoint::{local_addr, connections, connect, accept, recv_datagram, close, wait_idle, rebind, release, close_connection, peek, wait}`, `wait_on`) | `romevi-quic/src/endpoint/commands.rs` |
| `romevi-quic/src/endpoint.rs` (`Endpoint::{insert, adopt}`, `State::{incoming, refuse, forget_ip, expire}`) | `romevi-quic/src/endpoint/accept.rs` |
| `romevi-quic/src/endpoint.rs` (`State::{rebind, timeout, send, send_transmit, watch_writable, retry_blocked, receive, datagram}`) | `romevi-quic/src/endpoint/socket.rs` |
| `romevi-quic/src/endpoint.rs` (`State::{drive, drive_one, transmit_all, endpoint_events, events}`) | `romevi-quic/src/endpoint/drive.rs` |
| `romevi-game/src/image.rs` | `romevi-game/src/image/image.rs` |
| `romevi-game/src/memory.rs` | `romevi-game/src/image/memory.rs` |
| `romevi-game/src/guard.rs` | `romevi-game/src/image/guard.rs` |
| `romevi-game/src/lock.rs` | `romevi-game/src/image/lock.rs` |
| `romevi-game/src/repair.rs` | `romevi-game/src/image/repair.rs` |
| `romevi-game/src/script.rs` | `romevi-game/src/script/script.rs` |
| `romevi-game/src/frame.rs` | `romevi-game/src/script/frame.rs` |
| `romevi-game/src/story.rs` | `romevi-game/src/script/story.rs` |
| `romevi-game/src/holds.rs` | `romevi-game/src/script/holds.rs` |
| `romevi-game/src/pools.rs` | `romevi-game/src/entities/pools.rs` |
| `romevi-game/src/player.rs` | `romevi-game/src/entities/player.rs` |
| `romevi-game/src/spawn.rs` (module doc, the shared types) | `romevi-game/src/entities/spawn/mod.rs` |
| `romevi-game/src/spawn.rs` (the create and give tasks, tokens, strong handles, progress) | `romevi-game/src/entities/spawn/create.rs` |
| `romevi-game/src/spawn.rs` (ped cells, the give request, the animation block) | `romevi-game/src/entities/spawn/peds.rs` |
| `romevi-game/src/spawn.rs` (vehicle cells) | `romevi-game/src/entities/spawn/vehicles.rs` |
| `romevi-game/src/spawn.rs` (object cells) | `romevi-game/src/entities/spawn/objects.rs` |
| `romevi-game/src/spawn.rs` (tests) | `romevi-game/src/entities/spawn/tests.rs` |
| `romevi-script/src/runtime.rs` (`Runtime`, its state, settings, hooks and commands) | `romevi-script/src/runtime/runtime.rs` |
| `romevi-script/src/runtime.rs` (`Outbound`, `FightRule`, `Game`, the outgoing queue) | `romevi-script/src/runtime/outbound.rs` |
| `romevi-script/src/runtime.rs` (`ScriptPlayer`, the players) | `romevi-script/src/runtime/players.rs` |
| `romevi-script/src/runtime.rs` (`Resource`, starting, preparing and stopping one, `require`) | `romevi-script/src/runtime/resource.rs` |
| `romevi-script/src/runtime.rs` (`Runtime::tick`, callbacks) | `romevi-script/src/runtime/tick.rs` |
| `romevi-script/src/runtime.rs` (`lifecycle_tests`) | `romevi-script/src/runtime/lifecycle_tests.rs` |
| `romevi-script/src/classes.rs` (module doc, registry names, `primitives`, `part`, `Context`, `install`, `pure`, `load`, `record`, `Runtime::records`) | `romevi-script/src/classes/install.rs` |
| `romevi-script/src/classes.rs` (`waitable`, `delay`, `keep_waiting`, `caller`, `traceback`, `unhandled_rejections`, `threads`, `exec`) | `romevi-script/src/classes/threads.rs` |
| `romevi-script/src/classes.rs` (`TimerEntry`, `tick_timers`, `Runtime::before_tick`) | `romevi-script/src/classes/timers.rs` |
| `romevi-script/src/classes.rs` (`server`) | `romevi-script/src/classes/server.rs` |
| `romevi-script/src/classes.rs` (`IN_GAME_FILES`, `IN_GAME_API`, `install_game`, `load_game`) | `romevi-script/src/classes/ingamefunction.rs` |
| `romevi-script/src/classes.rs` (`fire_hook`, `fire_in`, `Runtime::{listens_to, fire, fire_with, deliver_events, started, stopping}`) | `romevi-script/src/classes/event.rs` |
| `romevi-script/src/classes.rs` (tests) | `romevi-script/src/classes/tests.rs` |
| `romevi-script/src/players.rs` | `romevi-script/src/classes/player.rs` |
| `romevi-script/src/blasts.rs` | `romevi-script/src/classes/world.rs` |
| `romevi-script/src/natives.rs` | `romevi-script/src/classes/natives.rs` |
| `romevi-script/src/nui.rs` | `romevi-script/src/classes/nui.rs` |
| `romevi-script/src/http.rs`, `http/tests.rs` | `romevi-script/src/classes/http.rs`, `classes/http/tests.rs` |
| `romevi-script/src/exports.rs` | `romevi-script/src/classes/exports.rs` |
| `romevi-script/src/commands.rs` | `romevi-script/src/classes/command.rs` |
| `romevi-script/src/spec.rs` | `romevi-script/src/classes/command/spec.rs` |
| `romevi-script/src/presence.rs` | `romevi-script/src/classes/discord.rs` |
| `romevi-script/src/profiles.rs` | `romevi-script/src/classes/profile.rs` |
| `romevi-script/src/sandbox.rs` | `romevi-script/src/sandbox/sandbox.rs` |
| `romevi-script/src/pattern.rs` | `romevi-script/src/sandbox/pattern.rs` |
| `romevi-script/src/output.rs` | `romevi-script/src/sandbox/output.rs` |
| `romevi-script/src/failure.rs` | `romevi-script/src/sandbox/failure.rs` |
| `romevi-script/src/lex.rs` | `romevi-script/src/sandbox/lex.rs` |
| `romevi-script/src/manifest.rs` (module doc, `FILE`, `KEYS`, the limits) | `romevi-script/src/manifest/mod.rs` |
| `romevi-script/src/manifest.rs` (`Manifest` and how it is read) | `romevi-script/src/manifest/read.rs` |
| `romevi-script/src/manifest.rs` (`ManifestError`, `note`, `located`) | `romevi-script/src/manifest/error.rs` |
| `romevi-script/src/manifest.rs` (`gone`, `near`, `distance`, `kind`, `check`, `check_page_file`) | `romevi-script/src/manifest/keys.rs` |
| `romevi-script/src/manifest.rs` (`Reading`, `line`, `locked`, `refuse`, `sequence`, `key`, `names`) | `romevi-script/src/manifest/reading.rs` |
| `romevi-script/src/manifest.rs` (`install`) | `romevi-script/src/manifest/install.rs` |
| `romevi-script/src/manifest.rs` (tests) | `romevi-script/src/manifest/tests.rs` |
| `romevi-script/src/ingame/game.rs` (`Keyboard`, `same_key`) | `romevi-script/src/ingame/game/keyboard.rs` |
| `romevi-script/src/ingame/game.rs` (`Space`, `Run`, `impl Space`) | `romevi-script/src/ingame/game/space.rs` |
| `romevi-script/src/ingame/game.rs` (`Runner::install_api`, `install_page`) | `romevi-script/src/ingame/game/install.rs` |
| `romevi-script/src/ingame/server.rs` (`define`, `start`, `everyone`, `send`, `cancel`, `one_to_wire`, `to_wire`, `targets`) | `romevi-script/src/ingame/server/calls.rs` |
| `romevi-script/src/ingame/server.rs` (`Runtime::{player_joined, player_left, function_*, stop_functions, define_again, take_run, settle_api, report_api}`) | `romevi-script/src/ingame/server/games.rs` |
| `romevi-script/src/sandbox/pattern.rs` (`to_value`, `values`, `start_at`, `no_specials`, `find_plain`, `failed`, `find`, `add_text`, `install`, `add_value`) | `romevi-script/src/sandbox/pattern/strings.rs` |
| `romevi-nui/src/ipc.rs` | `romevi-nui/src/shared/ipc.rs` |
| `romevi-nui/src/shm.rs`, `shm/layout_pins.rs` | `romevi-nui/src/shared/shm.rs`, `shared/shm/layout_pins.rs` |
| `romevi-nui/src/audio.rs` | `romevi-nui/src/shared/audio.rs` |
| `romevi-nui/src/h264.rs` | `romevi-nui/src/media/h264.rs` |
| `romevi-nui/src/ogg.rs` | `romevi-nui/src/media/ogg.rs` |
| `romevi-nui/src/launch.rs` (module doc, `CONTAINER`, `handle`, `owned`, `error`, `under_wine`, `wide`) | `romevi-nui/src/launch/mod.rs` |
| `romevi-nui/src/launch.rs` (`Sid`, the container, folder rights, `grant`, `granted`, `restricted_token`) | `romevi-nui/src/launch/token.rs` |
| `romevi-nui/src/launch.rs` (`Limits`, `job`) | `romevi-nui/src/launch/job.rs` |
| `romevi-nui/src/launch.rs` (`pipe`) | `romevi-nui/src/launch/pipes.rs` |
| `romevi-nui/src/launch.rs` (`Options`, `Priority`, `Isolation`, `Host`, `environment`, `Attributes`, `attributes`, `start`) | `romevi-nui/src/launch/start.rs` |
| `romevi-nui/src/main.rs` (module doc, `Arguments`, `arguments`, `clamp`, `main`) | `romevi-nui/src/bin/romevi-nui/main.rs` |
| `romevi-nui/src/main.rs` (`Waker`, `Delegate`, `Clipboard`, `Host`, `Stats`, `sound`, `Host::{run, flush, respond, block, serve, file, tick}`, `prepare_media`) | `romevi-nui/src/bin/romevi-nui/engine.rs` |
| `romevi-nui/src/main.rs` (`Phase`, the heartbeat, `report_panics`, `Host::{handle, publish, read_direct}`, `Read`, `shows`, `take`) | `romevi-nui/src/bin/romevi-nui/turn.rs` |
| `romevi-nui/src/main.rs` (`key`) | `romevi-nui/src/bin/romevi-nui/input.rs` |
| `romevi-api/src/examples.rs` (module doc) | `romevi-api/src/example_check/mod.rs` (the module is `example_check`, re-exported as `romevi_api::examples`: `check-sizes.py` takes a folder named `examples` for Cargo's examples) |
| `romevi-api/src/examples.rs` (`COVERAGE`, `WITHOUT_EXAMPLE`, `Report`) | `romevi-api/src/example_check/report.rs` |
| `romevi-api/src/examples.rs` (what the brief allows: the names' lists, `closest`, `did_you_mean`, `Name`, `name_kind`, `model_like`, `names_platform`) | `romevi-api/src/example_check/brief.rs` |
| `romevi-api/src/examples.rs` (`ClassView`, `Side`, `Natives`, `Index`, `on`, `Entry`, `home_of`, `params_text`, `entries`, `given_names`) | `romevi-api/src/example_check/load.rs` |
| `romevi-api/src/examples.rs` (`Tk`, `Token`, `lex` and the token helpers, `declared`) | `romevi-api/src/example_check/lex.rs` |
| `romevi-api/src/examples.rs` (`Check` and its methods but the natives') | `romevi-api/src/example_check/check.rs` |
| `romevi-api/src/examples.rs` (`Check::{native_global, native_of_player, domain, native_call}`) | `romevi-api/src/example_check/natives.rs` |
| `romevi-api/src/examples.rs` (`check_one`, `check_example`, `check`, `missing`, `required`, `check_all`) | `romevi-api/src/example_check/run.rs` |
| `romevi-api/src/examples.rs` (tests) | `romevi-api/src/example_check/tests.rs` |
| `romevi-api/src/classes.rs` (module doc, `SIDES`, `BASIC`, `Built`, `member_id`, `member_sides`, `pascal`, `camel`) | `romevi-api/src/classes/mod.rs` |
| `romevi-api/src/classes.rs` (`assemble`) | `romevi-api/src/classes/assemble.rs` |
| `romevi-api/src/classes.rs` (`member`, `add_members`) | `romevi-api/src/classes/members.rs` |
| `romevi-api/src/classes.rs` (`check_classes`, `check_signature`, `check_type`, `check_record`) | `romevi-api/src/classes/check.rs` |
| `romevi-api/src/classes.rs` (`type_names`, `tokenize`, `TypeParser`) | `romevi-api/src/classes/types.rs` |
| `romevi-api/src/classes.rs` (tests) | `romevi-api/src/classes/tests.rs` |
| `romevi-api/src/build.rs` (module doc, `SIDES`, `Problems`, `internal`, `Reference`, `build`, `reference`) | `romevi-api/src/build/mod.rs` |
| `romevi-api/src/build.rs` (`id_kinds`) | `romevi-api/src/build/ids.rs` |
| `romevi-api/src/build.rs` (`assemble`, `surface`) | `romevi-api/src/build/assemble.rs` |
| `romevi-api/src/build.rs` (`command_params`, `directive_params`, `directive_usage`, `commands`, `directive_default`) | `romevi-api/src/build/commands.rs` |
| `romevi-api/src/build.rs` (`events`) | removed in protocol 19, with `model::Event`, `docs::{Event, NotEvent}` and the id kind `event` |
| `romevi-api/src/build.rs` (`settings`, `permissions`, `takes_text`) | `romevi-api/src/build/settings.rs` |
| `romevi-api/src/build.rs` (`manifest`) | `romevi-api/src/build/manifest.rs` |
| `romevi-api/src/build.rs` (tests) | `romevi-api/src/build/tests.rs` |
| `romevi-api/src/luals.rs` (module doc) | `romevi-api/src/luals/mod.rs` |
| `romevi-api/src/luals.rs` (`KEYWORDS`, `identifier`, `tidy`, `comment`, `one_line`, `words`, `push_line`, `typed`, `fun_type`) | `romevi-api/src/luals/write.rs` |
| `romevi-api/src/luals.rs` (`new_class`) | `romevi-api/src/luals/class.rs` |
| `romevi-api/src/luals.rs` (`SIDE_TITLES`, `side`, `lua_type`) | `romevi-api/src/luals/side.rs` |
| `romevi-api/src/luals.rs` (`natives`, `new_param_type`, `new_result_type`, `domains`, `native_params`) | `romevi-api/src/luals/natives.rs` |
| `romevi-server/src/identity/names.rs` | `src/store/names.rs` (still `romevi_server::identity::names`): the profile store gives the names out, and `store` may not use `identity` |
| `romevi-server/src/app/catalog.rs` (`Catalog`, `ResourceState`, `State`) | `src/resources/listing.rs` (`app::catalog` and `console` re-export them): the script host publishes them, and `resources` no longer names `console` for them |
| `romevi-server/src/resources/api/player.rs` (`money`, `money_change`, `money_changed`, `money_asked`) | `src/resources/api/player/money.rs` (`player::{money_changed, money_asked}` re-exported) |
| `romevi-server/src/resources/api/player/tests.rs` (the hurt, fight and blast tests, and health) | `src/resources/api/player/combat_tests.rs`; the streets, command reply and settings tests `player/server_tests.rs`; the fixture stays |
| `romevi-client/src/platform/session.rs` (`Session::entities`, and the frame's reads of `status`, `in_world`, `others`) | `Session::frame_view`, a `FrameView` (`status`, `me`, `in_world`, `entities`, `others`) taken under one lock at the top of the frame; `entities` stays as the test-only `entities_at` |
| `romevi-client/src/frame/schedule.rs` (the vehicles filtered and cloned for `world::vehicles::tick`) | `world::vehicles::tick` takes every shared entity and reads the vehicles in place (`vehicles_of`) |
| `romevi-client/src/world/registry.rs` (`stand_ins`, `kept_cars`, `stand_ins_making`, `peds_making`, `vehicles_making`, read by the hits and the streets) | `registry::read_in_place` (`Copies::{vehicles, peds, stand_ins, kept_cars, making}`: one lock, no list); the old builders stay test-only |
| `romevi-natives`: the table parsed on its first use | `romevi_natives::load`, called last at the client's attach on its own thread |
| `romevi-client/src/world/spawn/orders.rs` (`SPAWN`, `SPAWNED`, `TELEPORT`, `GIVE_WEAPON`, `ARMOUR`), `combat/fight.rs` (`DAMAGE`, `REFUSED`), `combat/blasts/orders.rs` (`EXPLOSION`, `PROJECTILE`, `FIRE`, `REFUSED`, `vec3`), `world/vehicles/orders.rs` (`PROPOSAL`, `SEAT`, `SEAT_ORDER`), `world/peds/orders.rs` (`RELATIONSHIPS`, `read_relations`), `world/objects/orders.rs` (`PICKUP`), `world/streets/orders.rs` (`STREETS`, `ANSWER`, `APPEARANCE`) | `romevi_session::order` (the names; protocol 19 renames `ANSWER` to `STREET_ANSWER` "streetAnswer" and `APPEARANCE` to `APPEARANCES` "appearances") and `romevi_session::Order`'s typed bodies; each feature's `read` takes `&Order` |
| `romevi-client`: `orders(&[Event])`, `features(&[Event])`, `answers() -> Vec<Event>`, `platform::{shared_world, features}::receive(&[Event])` | the same functions over `&[Order]`; `answers() -> Vec<order::Spawned>`, each sent as `ToServer::Spawned` |
| `romevi-server/src/resources/entry.rs`, `host/` (`SPAWN`, `SPAWNED`, `TELEPORT`, `token`, `enqueue(id, Event)`, `send() -> Option<Event>`), `api/player.rs` (`GIVE_WEAPON`, `ARMOUR`) | `romevi_session::order`; `enqueue(id, Order)`, `send() -> Option<Order>`, `Prepared::token()` |
| `romevi-server/src/world/`: `fights::{DAMAGE, REFUSED}`, `blasts::REFUSED`, `objects::PICKUP`, `peds::RELATIONSHIPS`, `features::EVENT`, `Features::event`, `Decisions::order(to, &Event)`, `Service::{event, event_in}` | `romevi_session::order` and the `Order` variants (`Features::order`, `Relations::order`, `Decisions::order(to, &Order)`, `Service::{order, order_in}`) |
| `romevi-server/src/world/decisions.rs` (`Outgoing::Events(Vec<String>)`) | `Outgoing::Packets(Vec<u8>)`: every order is a `ToClient::Order` line |
| `romevi-server/src/resources/host/mod.rs` (`EVENTS`, the host's `events` count), `host/frames.rs` (the `EVENT` frame, `event_frame`), `Host::frame(source, frame)` | `Host::spawned(source, &Spawned)` from `ToServer::Spawned` (`host/packets.rs`), the count `answers`; `Host::frame(frame)` |
| `romevi_session::resource::{MAX_EVENTS_PER_SECOND, Event::{token, parse, request, from_request}}`, `push::MAX_EVENTS`, `Pushed::Events`, `shared_world::WORLD`, `features::EVENT` | `resource::MAX_ANSWERS_PER_SECOND` (answers to spawns); the rest is gone: orders come as `Pushed::Packets` holding `ToClient::Order`, and `Order::name()` names one |
| `romevi_link::Connection::send_event` | `Connection::push(&ToServer::Spawned(..))` |
| `crates/romevi-server/src/events.api.toml`, `events.examples.toml` | removed; what only they said of the hooks' payloads is in the classes' `*.api.toml` (`Vehicle.OnProposed`, `Vehicle.OnEntering`, `PlayerHit.bone`, `PlayerDeath.killer`) |
| `romevi-session/src/ui.rs` (`romevi_session::ui`: the game's own interactions, menus, dialogs, notices and their limits) | `romevi-session/src/gameui.rs` (`romevi_session::gameui`; the old path is not kept) |
| `romevi-session/src/resource/ui.rs` (module doc) | `romevi-session/src/nui/mod.rs` (`romevi_session::nui`, which re-exports every public item below; `romevi_session::resource::ui` is not kept) |
| `romevi-session/src/resource/ui.rs` (`MAX_FILES`, `MAX_FILE`, `MAX_BUNDLE`, `MAX_DOWNLOAD`, `MAX_INDEX`, `BLOB_CHUNK`, `MAX_SITES`) | `romevi-session/src/nui/limits.rs` |
| `romevi-session/src/resource/ui.rs` (`UiFile`, `UiIndex`, `UiEntry`, `UiIndex::{build, encode, parse, check, file, size}`) | `romevi-session/src/nui/index.rs` |
| `romevi-session/src/resource/ui.rs` (`MAX_PATH`, `check_path`, `mime`, `glob`, `is_glob`) | `romevi-session/src/nui/paths.rs` |
| `romevi-session/src/resource/ui.rs` (`MAX_LABEL`, `MAX_HOST`, `HTTPS_PORT`, `check_site`, `site_allows`) | `romevi-session/src/nui/sites.rs` |
| `romevi-session/src/resource/ui.rs` (tests) | `romevi-session/src/nui/tests.rs` |
| `romevi-server/src/resources/catalog/files.rs` (`load_ui`) | the same file, `load_page` (crate-private) |
| `romevi-client`: `Game::{call, run, bool, int, float, vector, entity, raw}(name: &'static str, ..)`, `game::natives::run(image, name: &str, ..)`, a native found by name on every call | the same methods over `impl NativeName`: `native!("NAME")` (a `&'static NamedNative`, found once per call site) or a plain `&'static str` (searched every call, as the GPL files write it); `combat::blasts::explosion_args` and `world::spawn`'s `steps`, `select` give `&'static NamedNative` |
