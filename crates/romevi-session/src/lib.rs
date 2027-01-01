// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! ROME VI's private session protocol, the client side.
//!
//! This crate holds the messages a game and a server exchange, their text and binary forms,
//! and what they mean: no sockets, no threads, no statics. The game's connection that carries
//! them is `romevi-link`'s. The client only reports what its game observes and applies what the
//! server decides; it decides nothing on its own.
//!
//! The dedicated server and every rule it enforces live in `romevi-server`, which depends on
//! this crate (never the other way round). The format functions here are public so the server
//! can share them; they only check that a message is well formed, not whether it is allowed.

pub mod assets;
pub mod blast;
pub mod body_pose;
pub mod bones;
pub mod clip;
pub mod entity;
pub mod inputs;
mod motion;
pub mod resource;
pub use motion::{Action, Combat, DRIVER, Gait, MAX_SEAT, Motion, Ride, Transform, action};
pub mod remote;
pub mod state;

/// The version of the session protocol. It is the second word of `JOIN`, `RESUME`, `INSPECT`,
/// `LISTEN` and `FILES`, and the `protocol` a server lists; a game and a server whose versions
/// differ do not talk.
///
/// Everything travels over one QUIC connection a game makes to the server's UDP port (ALPN
/// `romevi/1`, TLS 1.3, the server's key pinned: `romevi_quic::Trust`). Each conversation is a
/// bidirectional stream the game opens, and its first line says what it is:
///
/// - The control stream: `JOIN 17 guest <name> <key> [ticket] [lease]`, answered `JOINED <id>
///   <token>`; `RESUME 17 <token>` on a new connection takes the same seat back after the last
///   one was lost. One control stream a connection; the connection holds the seat from then on.
/// - `POLL`, answered with `STATE`: the roster (who is on the server, by id and name).
/// - `LOADED <epoch> free-roam`: the title is in that world in free roam, its
///   own story ended (the client ends every game script but its own once the
///   player is in control). Until it says so, the server sends this client no
///   other player's motion, ignores its own and lets no resource spawn it; a
///   `LOADED` without `free-roam` is refused with `ERROR story`, and a player
///   who has not reached free roam within [`FREE_ROAM_WITHIN`] is removed with
///   the same error.
/// - `INSPECT 17 <key>` (on a stream of its own): read the roster without taking a seat.
/// - `RESOURCES`, answered `RESOURCES <count>` and `<name>:<version>` for each running
///   resource (its version is the hash of its page). A resource's scripts stay on the server;
///   what a game gets of a resource is its page.
/// - `PUSH <length>` followed by packets ([`packet::ToServer`], one a line), answered `OK`;
///   among them the game's answer to a spawn (`spawned`, [`order::Spawned`]): the game is in
///   the world.
///
/// The pages' files come on a stream of their own, the files stream (`romevi_link::Connection::files`):
/// `FILES 17` (the seat is the connection's), answered `FILES`, and then, one request at a time:
///
/// - `UI <resource>`, answered `UI <size> <hash>`: the index of the resource's page
///   ([`nui::UiIndex`]), or `UI 0 -` when it has none.
/// - `BLOB <hash> <offset>`, answered `DATA <length>` and then `length` raw bytes: a piece
///   (at most [`nui::BLOB_CHUNK`]) of the index or of a page's file, named by its
///   BLAKE3 hash.
///
/// Both ends send the files stream's bytes after those of every other stream
/// ([`files::PRIORITY`]), so a page being downloaded never holds up a request, a push or the
/// players' state. One files stream a connection at a time.
///
/// Players' state goes as QUIC datagrams ([`datagram`]): a game's sync ([`state::Sync`]: its own
/// player's state and the entities it simulates) and the server's view in answer
/// ([`state::View`]: the players and entities near it), in up to nine parts.
///
/// What the server sends a player on its own comes on a second stream, the push stream
/// (`romevi_link::Connection::listen`): `LISTEN 17` (the seat is the connection's), answered `LISTENING`,
/// and then, as soon as each is ready, `DATA <length>` followed by packets
/// ([`packet::ToClient`], one a line, at most [`packet::MAX_PACKET`] bytes): the server's orders
/// ([`order::Order`], the packet `order`) among them. A stream ends when
/// its seat is taken back on another connection. A server or client of another version answers
/// `ERROR version`, and the client never falls back.
///
/// The server ends a connection with a code (`romevi_quic::Close`): a kick, a ban, the story, the
/// launcher's lease, the seat taken back elsewhere, the server stopping. A game reads the code as
/// the matching [`Error`] at once, with no request of its own in flight.
///
/// Protocol 12 replaced polling with the push stream: `STATE` carries no events (`~`) or
/// packet count (`+`) and `PULL` is gone. It also removed `NEARBY`, `HITS`, `WORLD` and the
/// hostile, wound and police tokens of `STATE` (protocols 8 and 9).
///
/// Protocol 13 added in-game functions: the `fn.*` packets of [`packet`].
///
/// Protocol 14 sends players' state as packed binary with deltas ([`state`]): `SYNC` carries
/// bytes and is answered `VIEW`, the UDP lane carries the same bytes, and `STATE` is the roster
/// only. A player's state gained its model, its health's maximum and more action flags, and lost
/// the wanted level. `romevi:world` (schema 2) also carries the server's population and
/// telemetry settings. Fights: a game reports its shots (`fight.shot`), the server orders
/// damage and deaths (`romevi:damage`, `romevi:refused`).
///
/// Protocol 15 adds shared entities (vehicles, [`entity`]): a sync also carries the state of
/// the entities its game simulates, and a view the entities near the player, as deltas; a game
/// proposes its own vehicle for the shared world (`vehicle.propose`), asks for seats
/// (`vehicle.seat`) and says when its player left one (`vehicle.leave`); the server answers on
/// the push stream (`romevi:proposal`, `romevi:seat`) and orders seats (`romevi:seatOrder`).
/// It also adds explosions, projectiles and fire: a game claims them ([`blast`]:
/// `blast.explosion`, `blast.projectile`, `blast.fire`, and `blast.burning` while its player
/// burns), says whether its game hooks are on (`game.hooks`), and the server orders them
/// (`romevi:explosion`, `romevi:projectile`, `romevi:fire`, `romevi:blastRefused`).
/// Phase 4, still 15 (nothing of it had shipped): views carry peds and objects resources create
/// (with a detail part, which vehicles use for their seats), a game's reports their state, a
/// shot may name the shared ped that fired it (`shooter`), a game says when a ped's task ended
/// (`ped.task`) and claims pickups (`pickup.take`); the server answers `romevi:pickup` and pushes
/// `romevi:relationships`.
/// Phase 5, still 15 (nothing of it had shipped either): shared streets. The server gives each
/// game the cells it populates (`romevi:streets`); a game proposes the pedestrians and traffic
/// its own population made there (`street.propose`), answered `romevi:street`, and they are
/// entities like the others, marked in a view by the kind byte's high bit
/// ([`entity::STREET`]). A door's detail carries its hash in the door system. A roster or a
/// listing may name up to [`PLAYER_CEILING`] slots (the server's owner sets `max_players`,
/// [`MAX_PLAYERS`] by default).
/// Protocol 16 (the scripting API) removes client scripts: `FILES`, `FETCH` and `CHUNK` are
/// gone (a page comes by `UI`/`BLOB`), `EVENT` takes only `romevi:spawned`, the push stream
/// carries no resource events for games' scripts, and every in-game function runs with the
/// API's values (the task id's API bit is gone).
/// Protocol 17 moves everything onto one QUIC connection on the server's UDP port: TCP is gone.
/// The control and push streams are streams of that connection (`LISTEN` and `VOICEJOIN` carry
/// no token any more), players' state goes only as datagrams with an 8-byte header (no MAC:
/// TLS authenticates them), and `SYNC`/`VIEW` frames, `DATAGRAM`, `KEEPALIVE` and `PING` are
/// gone (the transport keeps the connection alive). The game pins the server's key; the
/// server closes a connection with a code when it removes a player.
/// Phase 6, still 17 (nothing of 17 had shipped): the pages' files (`UI`, `BLOB`) left the
/// control stream for a stream of their own (`FILES`), sent after the others.
/// Protocol 18 adds the game's own UI for server resources ([`gameui`]): the server sends a game
/// the interactions it shows, a menu, a dialog, notices and the objective line (`ui.*`), and the
/// game reports what the player used, chose and answered, and once a session what it can show
/// (`ui.support`); an older game would refuse the new packets.
/// Protocols 12, 13, 14 and 15 never shipped; neither did 16 outside its owner's tests. A game
/// and a server talk only when both are 18.
/// The push stream also carries `romevi:features` beside `romevi:world` ([`features`]).
/// Protocol 19 types the server's orders ([`order`]): what went as named events with JSON
/// arguments (`EVENTS`, `romevi:spawn`, `romevi:damage` and the rest) is the packet `order`
/// ([`packet::ToClient::Order`]), and the game's answer to a spawn, once `EVENT romevi:spawned`,
/// is the packet `spawned` ([`packet::ToServer::Spawned`]). `EVENTS` and `EVENT` are gone.
/// Protocol 20 adds the game systems to the order `features` (schema 2,
/// [`features::Features::systems`]): the phone, the wheels, the law and the rest, each on or off,
/// as the owner set them or a resource set them for one player; orders of its own (the flight
/// recorder's, [`order::FlightRecord`], among them); to a player's state whether the player
/// crouches ([`action::CROUCHING`]), as the player's own game reports it, so the other games show
/// it; the game's own phone for server resources ([`phone`]): the orders `phone` and
/// `phonePicture`, the reports `phone.support`, `phone.state` and `phone.event`, and the phone in
/// a player's hand as three bits of their action flags ([`action::PHONE`]), so the others' copies
/// hold it too; and looks ([`look`]): the orders `look` (become this person), `lookPreview` (a
/// person only this player sees) and `looks` (what every player is drawn as), and the game's
/// answer `look.made`.
/// Also 20: streamed assets ([`assets`]). The files stream answers
/// `ASSETS` (the asset index's size and hash, `ASSETS 0 -` when no running resource streams
/// any) and `ASSET <hash> <offset>` (a piece of the index or of an asset file, as `DATA`), and
/// a seat may open a second files stream for them alone, `FILES <version> assets`; a
/// launcher fetches the same before the game starts on a stream of its own, `ASSETFILES
/// <version> <lease>` (its lease from `LAUNCHER`), answered `ASSETFILES`. A game reports its
/// assets' state with the packet `assets.state`.
/// Also 20: a game says when a shared entity it simulates is gone from it (`entity.lost`,
/// [`packet::ToServer::Lost`]), and the server hands it to another game.
/// Also 20: players' body poses ([`body_pose`]) on a datagram lane of
/// their own (`BODY_POSE`): a game sends the bones its player's animation moved and the clips it
/// played, and the server passes each player's newest on to the games near them, the nearest
/// most often. (Until protocol 30 the order `features` said whether a server shared them and
/// their clips; since, every server shares both.)
/// Also 20: a shared vehicle's body carries what its driver's game shows and does: its
/// headlights, high beams, brake lights, indicators and horn ([`entity::status`]), its open doors
/// ([`entity::door`], with the status) and its driver's steering, throttle, brake and handbrake
/// ([`inputs`], with the velocity).
/// Also 20: a change of weather under way in the order `world` (`blend`,
/// [`shared_world::Blend`]).
/// Also 20: car radios ([`radio`]): a vehicle's station in its detail in the views, the
/// driver's game's `vehicle.radio`, and the server's own station (the order `station`).
/// Also 20: voice on datagrams ([`datagram::voice`]): each frame of speech is a datagram of the
/// `VOICE` lane (lane 2), handed on by the server with who spoke it and how far it carries or that
/// it came on a channel; the `VOICEJOIN` stream is gone. The order `features` says whether the
/// server hands voice on (`voice`).
/// Protocol 21: a script's animation carries the game's IK flags and how long it blends in and
/// out, in milliseconds: the order `animation` (`ikFlags`, `blendInMs`, `blendOutMs`) and a
/// shared ped's animation task (after its AI flags: the IK flags as 4 bytes, the blends as 2
/// each). Its dictionary and clip names may be up to 128 characters
/// ([`entity::MAX_ANIMATION_TEXT`]).
/// It also adds a blip's label and colour ([`order::marks::Blip`]'s `label`, `colour`), and
/// the order `passThrough` ([`order::PassThrough`]): which other players a game's player passes
/// through, as resources set it.
/// It also adds weapon attachments ([`weapon_attachments`]): the order `weaponAttachments` tells every
/// game the attachments a resource put on a player's weapon, and each game puts them on that
/// player's weapon object.
/// Protocol 22: a server seats [`PLAYER_FLOOR`] (1) to [`PLAYER_CEILING`] (2048) players, in
/// its roster and its listing, and the roster (`STATE`) may be longer than [`FRAME_LIMIT`], up
/// to [`ROSTER_LIMIT`].
/// Protocol 23: a look carries the colour key of each piece not worn in its normal colour
/// ([`Look`]'s `variants`): the orders `look` and `lookPreview` have `variants`, and `looks` has
/// them by player.
/// Protocol 24: the order `spawnHeld` ([`order::SpawnHeld`]) tells a game whether a resource
/// holds its player's spawn, so its loading screen comes down for the resource's screen.
/// Protocol 25: a native's pointer argument may be a struct (`{"struct": …}`) or a GUID
/// (`{"guid": …}`), a handle may come as `{"handle": …}`, and a struct comes back as
/// `{"struct": "<hex>"}` (`romevi_natives`); `Native.Out` takes `guid`.
/// Protocol 26: the order `world` carries the clock's speed ([`shared_world::Environment`]'s
/// `speed`, absent when it is 30), and bucket 0's sky may be a resource's.
/// Protocol 27: a player's armour is the server's, as their health is: the order `damage`
/// carries the armour left after the hit ([`order::Damage`]'s `armour`), and the game sets it.
/// Protocol 27: a vehicle's detail says after its radio whether it is an emergency vehicle that
/// traffic gives way to ([`entity::VehicleDetail`]'s `emergency`).
/// Protocol 27: the order `attributeRanks` ([`order::AttributeRanks`]) gives a game the
/// character attribute ranks the server keeps for its player.
/// Protocol 27: the order `carries` ([`order::Carries`]) tells every game who carries whom, as
/// the server keeps it.
/// Protocol 27: the order `spectate` ([`order::Spectate`]) makes a game's player a spectator of a
/// place, a player or a shared entity, moves the feed, or lets them go.
/// Protocol 27: a player's sit ([`sit`]): the game says when its player settles on a seat or
/// another of the game's scenario points and when they leave it (`player.sit`), and the server
/// tells every game each player's sit (the order `sits`), so their stand-ins sit there too.
/// Protocol 27: the order `money` ([`order::Money`]) tells a game its player's cash and bank as
/// the server keeps them, and the game reports its own money's changes (`money.moved`).
/// Protocol 27: the order `phoneModels` ([`order::PhoneModels`]) tells every game which phone
/// each player takes out, kept by the server.
/// Protocol 27: the orders `mapPart` ([`order::MapPart`]) and `sceneryHide`
/// ([`order::SceneryHide`]) tell every game the map parts of the game's own world and the
/// scenery objects resources show or hide, and when one is given back to the game's own.
/// Protocol 27: photos of a player's game (`crate::photo`): the order `photo`, and the game's
/// `photo.part` and `photo.failed`.
/// Protocol 27: a server may hold a joining player before their seat while its resources decide
/// (a ban list, a whitelist, a queue): it answers `JOIN` with `HELD <progress> <message>` lines
/// ([`Held`], again every [`HELD_EVERY`]) before `JOINED`, and refuses with
/// `ERROR refused <text>`; a kick carries its reason (`ERROR kicked <text>`, and the connection's
/// close reason `kicked <text>`). Texts travel escaped ([`text`]).
/// Protocol 28: a ped's tasks `turn` (to face a heading, then stand) and `ride` (go with a
/// player, on foot and in the vehicle they are in), and the game's `ped.ride` asking a seat for
/// a ped that rides.
/// Protocol 28: the order `pedLooks` ([`order::PedLooks`]) tells every game the looks resources
/// gave shared peds (`ped:SetSkin`), so each game dresses its copy of the ped in it.
/// Protocol 28: the order `condition` ([`order::Condition`]) tells a game whether a resource
/// made its player invincible or frozen ([`entity::player_flag`]).
/// Protocol 29: a vehicle's plate, dirt and engine lock in its detail; `vehicle.dirt`,
/// `vehicle.plate`. After the radio's station a shared vehicle's detail carries a byte of bits
/// (emergency vehicle, as in 27; engine locked, dirt known, plate known), then the dirt (0 to [`entity::DIRT_STEPS`]) and the
/// plate ([`plate::Plate`]: its length, 1 to 8, and its bytes) when known; a street proposal's
/// appearance carries the car's plate (`plate`).
/// Protocol 29: the asset index lists streamed textures (`.dds`, kind `texture`), and the order
/// `textureReplacements` ([`order::TextureReplacements`]) gives a game the whole map of the
/// game's textures that show a streamed one instead.
/// Protocol 30: the game systems `name_plates` and `character_wheel` are gone from the order
/// `features`, and so are its `mapIdleEntry`, `bodyPoses` and `bodyPoseClips`: the game no longer
/// draws names over players' heads, its "Explore Leonida" map entry is always removed, players'
/// body poses and their clips are always shared and the character wheel is always disabled.
/// Protocol 30: a server runs any number of resources. A game asks for the running ones a page
/// at a time (`RESOURCES <start>`); each answer (`RESOURCES <total> <start> <list hash>
/// <name>:<version>...`) holds up to [`resource::PER_ANSWER`] of them and fits one frame
/// ([`resource::answer`], [`resource::Gathered`]).
/// Protocol 30: a near voice frame carries where its speaker is ([`datagram::voice`]), and the
/// game places the voice there instead of on the speaker's stand-in. The players' looks, their
/// weapon attachments and sits, the carries and the vehicles' looks are sent to a game only for
/// what it shows, when it comes into its view.
/// Protocol 31: a shared entity's entry carries what its simulating game takes up at a new
/// generation ([`entity::Take`]): the whole body when it is handed over, otherwise only the parts
/// a resource changed, so a resource's change no longer sets a moving vehicle back.
/// Protocol 32: the map's broken and looted objects ([`map_object`]: the packet `map.object`,
/// the order `mapObjects`).
/// Protocol 33: a relayed frame of speech carries the voice effect its listener hears it through
/// ([`datagram::voice`]), and the order `voiceEffects` ([`voice_effect`]) gives every game the
/// effects resources defined.
/// Protocol 34: a vehicle's broken doors, tyres and windows in its detail
/// ([`condition::VehicleCondition`], after the plate); `vehicle.condition`.
/// Protocol 35: entries and pages of resources in the game's own pause menu
/// ([`gameui::pause`]): the packets `ui.pause.*`, and what a game can do of it in `ui.support`.
/// Protocol 35: the order `world` says how much fuel vehicles use
/// ([`shared_world::Environment::fuel_use`]).
/// Protocol 36: the order `fastened` ([`order::Fastened`]) tells a game which players resources
/// attached to which player or shared entity, at which bone and offset, of those it shows.
/// Protocol 36: a vehicle's detail says whether it is fireproof ([`entity::VehicleDetail`]).
/// Protocol 36: the order `seatOrder` that takes a player out can have them jump out at once
/// ([`order::SeatOrder`]'s `jump`).
/// Protocol 37: a game tells the server what shared thing its player aims at (`fight.aim`,
/// [`packet::ToServer::Aim`]), on a change.
/// Protocol 38: in-game functions are Pluto 0.14.0 (they were Lua 5.4), `fn.define` says whether
/// the resource is in Pluto's compatible mode (`compatible`).
/// Protocol 39: a look may have a height ([`Look`]'s `height`): the orders `look` and
/// `lookPreview` have `height`, `looks` and `pedLooks` have `heights`, and `look.made` says when the
/// game could not give it (`heightless`).
/// Protocol 39: the anti-cheat's opaque words between a player's PC and the server (`guard.note`,
/// `guard.ask`, [`guard`]), and what a resource's in-game functions did to the player
/// (`script.effect`).
/// Protocol 39: a vehicle's detail says whether it is held in place and whether it is invincible
/// ([`entity::VehicleDetail`]).
/// Protocol 39: interactions on every object of a model ([`gameui::Target::Model`]), with the place
/// of a use on one ([`packet::ToServer::UiUsed`]), and an interaction's offset in its entity's
/// frame.
/// Protocol 39: an object's flag that nothing collides with it
/// ([`entity::object_flag::NO_COLLISION`]), and a [`order::Fastening`]'s subject may be an entity.
/// Protocol 39: the order `takeWeapon` ([`order::TakeWeapon`]) takes a weapon out of the player's
/// inventory.
/// Protocol 39: the server holds the player's ammunition: the order `ammo` ([`order::Ammo`]), the
/// packets `ammo.type`, `ammo.gained` and `ammo.report`, and the number of the pull (`pull`) on a
/// shot.
/// Protocol 40: the order `model` ([`order::Order::Model`]) asks a game for a model's size and bones,
/// which it answers with `model.facts` ([`packet::ToServer::Model`]).
/// Protocol 40: a vehicle's detail says how a resource changed the way it drives
/// ([`handling::Handling`]), behind a second byte of what it has.
/// Protocol 40: a door says how far the server holds it open, and how it gets there
/// ([`held_door`]).
/// Protocol 41: a game that runs in another game runtime says so once after its join (`game.check`,
/// [`packet::ToServer::Check`]).
/// Protocol 42: a blip says whether its icon stays on the big map at every zoom
/// ([`order::marks::Blip::every_zoom`]), and a game is told whom of those it is shown its player cannot
/// hurt ([`order::Order::Spared`]).
/// Protocol 42: the server's particle effects: the orders `particlePlay`, `particlesPut` and
/// `particlesStop` ([`order::particles`]).
/// Protocol 42: angles are what their types say. A pose's heading is radians (a game sent radians
/// divided by 57.3) and the rotation of bodies, rides, fastenings, markers and seats degrees (games
/// sent and showed radians); an aim point is where the camera looks. A game says how what it
/// simulates is every half second even when it did not change ([`control::Deltas`]).
/// Protocol 42: a vehicle's doors are thirty-two bits, not six, in its body, in what a simulating
/// game takes up and in its broken parts ([`entity::door`], [`condition::DOORS`]).
/// Protocol 42: a resource records the player's microphone if they allowed it before they joined
/// ([`record`]): the orders `record` and `recordStop`, the game's `record.started`, `record.refused` and
/// `record.ended`, and the capture stream (`CAPTURE <version>`) that carries the recordings.
/// Protocol 42: a resource records the player's game the same way: the order `record` carries the
/// picture's width, frames a second and bitrate ([`screen::Video`]), the recording is a fragmented MP4
/// file ([`mp4`]), and a part of a recording may be as large as a frame's raw bytes
/// ([`record::PART_MAX`]).
/// Protocol 42: the order `mapBounds` ([`order::MapBounds`]) tells every game the boxes
/// resources' maps fill.
/// Protocol 42: a vehicle's detail says whether its alarm sounds ([`entity::VehicleDetail`]'s
/// `alarm`, a bit of its second byte), and a game says when one went off or, simulating it,
/// stopped (`vehicle.alarm`, [`packet::ToServer::Alarm`]).
/// Protocol 42: the order `unlocks` ([`order::Unlocks`]) tells a game the single items resources
/// opened or closed for its player.
/// Protocol 42: a resource's page index lists its game movies (`gfx_movies`), and a resource
/// with game movies and no page has an index of its own.
/// Protocol 42: a ped's task may be to flee from someone ([`entity::Task::Flee`]) or to cower
/// ([`entity::Task::Cower`]).
/// Protocol 42: a resource's fire lasts as long as it says, and the order `fireOut`
/// ([`order::FireOut`]) puts out what burns at a place.
/// Protocol 42: a game says when its player starts and stops using a game model's screen that shows
/// a resource's page (`screen.used`, [`packet::ToServer::ScreenUsed`]).
/// Protocol 42: the game's own street events. The order `worldEvents` ([`order::WorldEvents`]) tells a
/// game whether it may host one now and which places are taken; the game says in `event.report`
/// ([`packet::EventReport`]) whether it can host, what it started, what is over, what the event's script
/// made or took over and where its people sit. The server answers with `eventAnswer` and
/// `eventEntities` ([`order::EventEntities`]), ends one with `eventEnd`, and a view marks a running
/// event's entities ([`entity::EVENT`]).
/// Protocol 42: the server holds what is in a vehicle's tank ([`entity::VehicleDetail::fuel`]). The
/// game that simulates the vehicle says its level and what its tank takes (`vehicle.fuel`), and that
/// it was filled up at a gas station (`vehicle.filled`), never a price; the order `tank`
/// ([`order::Tank`]) puts the server's level back.
/// Only a game and a server that are both 42 talk.
/// Protocol 42: the picture of a recording of the game may be Motion JPEG in the same file (sample entry
/// `jpeg`, [`mp4::Codec`]), made when the player's PC has no H.264 encoder that works; the server reads
/// the codec from its first part.
/// Protocol 42, since its first release (a side that does not know these drops or leaves them out):
/// a vehicle's body says that its siren's lights are on and its sound is off
/// ([`entity::status::SIREN_MUTED`]); a player's action flags say when they are on the game's own way
/// into a vehicle's seat or out of it ([`action::BOARDING`]); the order `photo` may carry a camera
/// ([`photo::Camera`]), and a photo's parts say that it was taken from there; `nui.focus` with
/// `focus: false, cursor: true` gives the resource's page the mouse alone
/// ([`packet::ToClient::NuiFocus`]), where before it gave the page nothing.
/// Protocol 42, since its second release: a player signs in to the server's console with its RCON
/// password in a field of the framework's own ([`console`]): `console.support`, `console.signIn`,
/// `console.ask` and `console.told`, said only between two sides that know them.
/// Protocol 42, since its second release: a game says whether it can make a shared ped fall
/// (`ped.support`), and only one that said so is told how peds fight and which fall (the order
/// `pedFights`, [`order::PedFights`]).
/// Protocol 42, since its second release: a game says that the game's own Repair at a gas station
/// mended a shared vehicle (`vehicle.repaired`), to a server that names the game system
/// `vehicle_repair_service`. The server mends it for every game when it counts (the views' repair
/// count, [`condition::VehicleCondition::repairs`]), or says nothing.
/// Protocol 42, since its second release: everything fitted on a shared vehicle, its paint and liveries
/// among it, is the same for every player ([`vehicle_parts`]): `vehicle.parts.support`, `vehicle.parts`
/// and the order `vehicleParts`, said only between two sides that know them.
/// Protocol 42, since its second release: the features may say what a game does with its aim help
/// ([`features::aim`]): the field `aimAssist` for the preset and the strength, and the game system
/// `aim_assist`. Without the field a game leaves the player's own help.
/// Protocol 43: a script's animation may keep its clip to some of the body's bones: the order
/// `animation` carries `filter`, the 32-bit hash of a bone filter's name (0 none), and a shared
/// ped's animation task carries it after its blends (4 bytes). What the game does with it is
/// an unverified reading, not yet seen in the game.
/// Only a game and a server that are both 43 talk.
pub const VERSION: &str = "43";
pub mod capture;
pub mod condition;
pub mod console;
pub mod datagram;
pub mod dirt;
pub mod discovery;
pub mod features;
pub mod files;
pub mod fuel;
pub use files::Files;
pub mod guard;
pub mod handling;
pub mod held_door;
pub mod look;
pub mod map_object;
pub mod model;
pub mod mp4;
pub mod native_args;
pub use look::{LOOK_HEIGHTS, Look};
pub mod vehicle_look;
pub use vehicle_look::VehicleLook;
pub mod nui;
pub mod occlusion;
pub mod order;
pub mod vehicle_parts;
pub mod weapon_attachments;
pub use order::Order;
pub mod packet;
pub mod permission;
pub mod phone;
pub mod photo;
pub mod plate;
pub mod push;
pub mod radio;
pub mod screen;
pub mod sit;
pub mod sky;
pub mod voice_effect;
pub use push::Pushed;
mod wire;
pub use wire::{Duplex, Wire};
pub mod gameui;
pub mod gfx;
pub mod lan;
pub mod mark;
pub use mark::PROTOCOL_MARK;
pub mod shared_world;

mod control;
pub mod error;
mod ids;
mod limits;
pub mod record;
mod validate;

pub use control::{
    Answer, Deltas, HELD_EVERY, Held, MAX_HELD_MESSAGE, Snapshot, Update, held_line, parse_answer,
    parse_joined, parse_snapshot,
};
pub mod text;
pub mod turn;
pub use error::Error;
pub use ids::{Player, PlayerId};
pub use limits::{
    CONNECT_TIMEOUT, DEFAULT_ADDRESS, FRAME_LIMIT, FRAME_TIMEOUT, FREE_ROAM, FREE_ROAM_WITHIN,
    MAX_DATA, MAX_LOOK_PIECES, MAX_PLAYERS, MODE, PLAYER_CEILING, PLAYER_FLOOR, PLAYER_ROLE,
    RECONNECT_WINDOW, ROSTER_LIMIT,
};
pub use validate::{
    check_lease, check_token, key_word, parse_field, validate_key, validate_name, validate_ticket,
};
