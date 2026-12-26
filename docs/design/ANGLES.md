# Angles: what counts radians and what degrees

**The game's natives count radians.** The exceptions are a camera's field of view (degrees) and the
rotation in `PLAY_ENTITY_SCRIPTED_ANIM`'s block (degrees). **ROME VI counts degrees**: scripts,
resources' natives aside, the server, views, bodies, a player's vehicle, fastenings, markers, sits,
world pages, files. The one place it counts radians is a pose's heading
(`romevi_session::Transform`) and what is made of it (spawn orders, bots' places).

The two meet only where a native is called: `romevi-client/src/game/angles.rs` for rotations and
cameras, `game/motion.rs` for the headings of peds and copies. A resource that calls a native
itself gives and gets radians (`math.rad`, `math.deg`), as the natives guide says.

Build: 1.0.2.1. Offsets are from the image base. "Read" means the unit was read in the game's
code: an angle brought into a turn by 2 pi, handed out of an arc tangent, or given to a sine and
cosine without a conversion. "Seen" means it was also seen in play.

| Native | Unit | How it is known | Ours before | Ours now |
|---|---|---|---|---|
| `GET_ENTITY_HEADING` (`+0x2084FA0`) | radians, 0 to 2 pi | read; seen: reported headings are the way players ran, 0.03 rad off (385 samples, 2026-12-25) | taken for degrees: a player's heading (sent, `player:GetHeading`), voice, the combat roll, a ped's turn | converted (`game/local.rs`, `world/peds`) |
| `SET_ENTITY_HEADING` (`+0x3C27550`) | radians | read | given degrees at a spawn, by the combat roll and for the look preview; a stand-in's and a copy's were radians by two mistakes that cancelled | radians |
| `GET_ENTITY_ROTATION` (`+0x1B4F1D0`) | radians | read; seen: vehicles' headings within pi and along their way, 0.04 rad off (23 samples) | handed on as "degrees" to the server, the views and `entity:GetRotation` | converted (`angles::rotation`) |
| `SET_ENTITY_ROTATION` (`+0x1B3AEA0`) | radians | read | given what a body had: right for what a game reported, wrong for what a script set | converted (`angles::turn`) |
| `GET_GAMEPLAY_CAM_ROT` (`+0x1B4F1D0`) | radians | read | taken for degrees: aim points and the voice listener looked almost north | converted (`angles::camera`) |
| `GET_FINAL_RENDERED_CAM_ROT` (`+0x1B4F1D0`) | radians | read; world pages use it only where the game's viewport record does not read (`romevi_game::viewport`), and check it against the game's own projection | the check aimed its test point by degrees and fell back to degrees | radians first and as the fallback |
| `GET_FINAL_RENDERED_CAM_FOV`, `SET_CAM_FOV` (`+0x5DAD420`) | degrees | read: kept within 1 to 130 | degrees | unchanged |
| `SET_CAM_ROT` (`+0x1B3AEA0`) | radians | read; found in the game by FasterMP | only ever 0 | unchanged |
| `SET_ENTITY_ANGULAR_VELOCITY` | radians a second | not read to the end: handed to the physics, whose unit it is | radians a second | unchanged |
| `ATTACH_ENTITY_TO_ENTITY` (`+0x3C36900`) | radians | read: half of it goes to a sine and cosine | a fastening's degrees given as they are; a carry's is 0 | converted |
| `_CREATE_MARKER`'s object, `+0x38` (`+0x39FB9F0`) | radians | read: copied to the marker's draw entry (`+0x20`), whose sine and cosine are taken | degrees given as they are | converted |
| `VI_CREATE_PED_ASYNC` (`+0x4BED600`), `VI_CREATE_VEHICLE_ASYNC` (`+0x4AB8920`) | radians | read | degrees for a stand-in and a preview person (then put right by the next call); radians for shared copies | radians |
| `TASK_ACHIEVE_HEADING` (`+0x5E53090`) | radians | read | given `ped:TurnTo`'s degrees | converted |
| `TASK_GO_STRAIGHT_TO_COORD`, the heading to end with | radians | read | right for degrees, given radians: about north | radians |
| `TASK_START_SCENARIO_AT_POSITION` (`+0x44DDB80`) | radians | read | the scenario point's own number: right in value, called degrees | converted both ways |
| `_GET_SCENARIO_POINT_HEADING` (`+0x5456FD0`) | radians | read | called degrees, so it was a few degrees | converted |
| `_GET_HEADING_OF_ENTITY_BONE` (`+0x5EFB3E0`) | radians | read | `entity:AskBone` handed it on as degrees | converted (`model.lua`) |
| `_START_PTFX_LOOPED_AT_COORD`, `_START_PTFX_LOOPED_ON_ENTITY`, `_TRIGGER_PARTICLE_FX_NON_LOOPED_AT_COORD` | radians | read for the one played once (`+0x29849E0` takes its sine and cosine); not found within four calls for the looped two, taken to be alike | new in protocol 42 | converted (`world/particles/game.rs`) |
| `TASK_WANDER_STANDARD`'s heading | not known | no wrap or sine found within four calls | 10.0 | unchanged: only where a wander sets off to |
| `GET_VEHICLE_DOOR_ANGLE_RATIO`, `_GET_DOOR_OPEN_RATIO`, `_SET_DOOR_OPEN_RATIO` | no angle: 0 to 1 | their use | ratios | unchanged |

Blips are given no rotation by ROME VI. Cars towed or on a trailer are shared vehicles like any
other, and hang by the game's own means.

Natives ROME VI does not call but resources may, read the same way: radians for
`GET_CAM_ROT`, `GET_GAMEPLAY_CAM_RELATIVE_HEADING`, `GET_GAMEPLAY_CAM_RELATIVE_PITCH`,
`SET_PED_DESIRED_HEADING`, `_SET_HELI_DESIRED_HEADING`, `GET_VOLUME_ROTATION`,
`SET_VOLUME_ROTATION`, `GET_HEADING_FROM_VECTOR_2D`, and the spot and rect lights' angles (kept in
degrees inside, converted by the natives themselves).
