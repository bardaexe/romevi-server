// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The switcher's packets and its frame.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use romevi_game::ui::switch_tiles::fields::Tile;
use romevi_game::ui::{open_screens, screen_text};
use romevi_session::Look;
use romevi_session::gameui::switcher::{self, Entry, Options};
use romevi_session::packet::{ToClient, ToServer};
use serde_json::json;

use super::art::Art;
use super::help::{self, Help};
use super::layout::{self, Block, Shown, Shows};
use super::portraits::{Picture, Portraits};
use super::tiles::{Tiles, first_shown};
use super::wheel::{Buttons, Told, Wheel};
use crate::game::local::Reading;
use crate::game::{Game, native};

/// The control group the player's own actions are read in.
const PLAYER_CONTROLS: u32 = 0;
/// `INPUT_SWITCH_CHARACTER`: what the story has the player press while the switch is up ("Hold
/// `INPUT_SHOW_SWITCH_CHARACTER` and press `INPUT_SWITCH_CHARACTER` to switch characters"). On a pad it
/// is RB (R1), and LB (L1) in the game's layout for the left hand. It moves the highlight on.
const NEXT: u32 = 0x970E_ED9E;
/// `INPUT_FRONTEND_LB` and `_RB`: the shoulder button that is not [`NEXT`] moves the highlight back.
/// Nothing on the D-pad does: its right is the key that opens the switcher.
const SHOULDERS: [u32; 2] = [0xE885_EF16, 0x17BE_C168];
/// What else the shoulder buttons do: `INPUT_COVER`, `INPUT_COVER_AIM`, `INPUT_OPEN_EMOTE_WHEEL` and
/// `INPUT_OPEN_WHEEL_MENU`. Held back while the switcher is up.
const SHOULDERS_DO: [u32; 4] = [0xDE79_4E3E, 0x16F0_C00F, 0xE2B5_57A3, 0xAC4B_D4F1];
/// `INPUT_GAME_MENU_ACCEPT` and `_CANCEL`: the game's menus' own buttons, on the keyboard and on a
/// pad.
const ACCEPT: u32 = 0x43DB_F61F;
const BACK: u32 = 0x3085_88E6;
/// How long a row of ours takes to come up, and to go: the game's own fades too.
const FADE: Duration = Duration::from_millis(200);
/// A screen's shape when the game does not say.
const USUAL_ASPECT: f32 = 16.0 / 9.0;

/// Whether the player holds the switch's key: read by `world::systems::controls` before it
/// disables the key for the frame.
static KEY: AtomicBool = AtomicBool::new(false);

/// The character switch's key is down or not, on the keyboard or the pad.
pub(crate) fn key_held(down: bool) {
    KEY.store(down, Ordering::Release);
}

#[derive(Default)]
pub(in crate::gameui) struct Switcher {
    wheel: Wheel,
    portraits: Portraits,
    tiles: Tiles,
    /// The entries that came so far of a list in parts.
    coming: Vec<Entry>,
    options: Options,
    /// The first character on the tiles.
    first: usize,
    /// The row of ours that was drawn last, how far it came up, and when that was.
    row: Vec<Tile>,
    shade: f32,
    drawn: Option<Instant>,
    /// The pictures the server sent, by name: waiting for the game's store, then in it.
    sent: HashMap<String, Vec<u8>>,
    pictures: HashMap<String, Picture>,
    art: Option<Result<Art, String>>,
    /// The look of the phone's owner, whose portrait is made too ([`super::super::owner`]).
    owner: Option<Look>,
    /// The look they have only just taken on: shown at once if its portrait is kept, made later.
    passing: Option<Look>,
    /// The game's help box while it is up.
    help: Help,
    /// The server was told what this game can show.
    told: bool,
}

/// Whether a packet is the switcher's.
pub(in crate::gameui) fn ours(packet: &ToClient) -> bool {
    matches!(
        packet,
        ToClient::UiSwitcher { .. }
            | ToClient::UiSwitcherOptions(_)
            | ToClient::UiSwitcherSelect { .. }
            | ToClient::UiSwitcherShow { .. }
            | ToClient::UiSwitcherPicture(_)
    )
}

impl Switcher {
    pub(in crate::gameui) fn receive(&mut self, packet: ToClient) {
        match packet {
            ToClient::UiSwitcher { entries, more } => {
                let room = switcher::MAX_ENTRIES.saturating_sub(self.coming.len());
                self.coming.extend(entries.into_iter().take(room));
                if !more {
                    let entries = std::mem::take(&mut self.coming);
                    self.wheel.set(switcher::checked(entries));
                }
            }
            ToClient::UiSwitcherOptions(options) => self.options = options,
            ToClient::UiSwitcherSelect { key } => self.wheel.select(key),
            ToClient::UiSwitcherShow { open } => self.wheel.ask(open),
            ToClient::UiSwitcherPicture(picture) => self.keep(picture),
            _ => {}
        }
    }

    /// A picture of the server's, until the game's store takes it.
    fn keep(&mut self, picture: romevi_session::phone::Picture) {
        let Ok(picture) = picture.checked() else {
            return;
        };
        let full = self.sent.len() + self.pictures.len() >= switcher::MAX_PICTURES;
        if full || self.pictures.contains_key(&picture.name) {
            return;
        }
        if let Ok(png) = base64::engine::general_purpose::STANDARD.decode(&picture.png) {
            self.sent.insert(picture.name, png);
        }
    }

    /// The session was taken back: nothing of its server's stays but the portraits, for when
    /// the player comes back to it.
    pub(in crate::gameui) fn clear(&mut self, game: &Game) {
        self.wheel = Wheel::default();
        self.portraits.clear(game);
        self.tiles.clear(game);
        self.help.show(game, None, Instant::now());
        self.coming.clear();
        self.options = Options::default();
        self.first = 0;
        self.row.clear();
        self.shade = 0.0;
        self.drawn = None;
        self.sent.clear();
        self.pictures.clear();
        self.owner = None;
        self.passing = None;
        self.told = false;
    }

    /// The phone shows its owner by the portrait of `look` from now: it is made like an entry's,
    /// after them. While they look so only for a moment (`passing`), one made earlier is all it gets.
    pub(in crate::gameui) fn owner_looks(&mut self, look: Option<Look>, passing: bool) {
        (self.owner, self.passing) = if passing { (None, look) } else { (look, None) };
    }

    /// The owner's portrait in the game's picture store, once it is made.
    pub(in crate::gameui) fn owner_picture(&mut self, game: &Game) -> Option<Picture> {
        let look = self.owner.as_ref().or(self.passing.as_ref())?;
        self.portraits.check(game);
        self.portraits.of(look)
    }

    /// One frame, for a player with a seat: `reading` once they are in the world.
    pub(in crate::gameui) fn step(
        &mut self,
        game: &Game,
        reading: Option<&Reading>,
        now: Instant,
        out: &mut Vec<ToServer>,
    ) {
        self.tell(out);
        self.tiles.hold(game, now);
        let at = reading.map(|reading| reading.position);
        self.prepare(game, at, now);
        let dead = game
            .ped()
            .is_some_and(|ped| game.bool(native!("IS_ENTITY_DEAD"), &[ped]));
        // With the phone in the hand the key is the phone's.
        let covered = crate::platform::join::hides_ui()
            || crate::platform::phone_screen::out()
            || open_screens::now(game.image()).menu;
        let may = reading.is_some() && !dead && !covered;
        let buttons = self.buttons(game);
        match self.wheel.step(now, buttons, may) {
            Some(Told::Opened) => {
                tracing::info!(
                    "switcher: up with {} characters, {} portraits made",
                    self.wheel.entries().len(),
                    self.portraits.made()
                );
                out.push(ToServer::UiSwitcherOpened);
            }
            Some(Told::Closed(reason, key)) => {
                tracing::info!("switcher: down ({reason:?}, {key:?})");
                out.push(ToServer::UiSwitcherClosed { reason, key });
            }
            None => {}
        }
        let more = self.wheel.entries().len() > 1;
        let words = match self.wheel.highlighted() {
            Some(_) => help::words(more, self.wheel.held()),
            None => None,
        };
        self.help.show(game, words, now);
        if let Some(highlight) = self.wheel.highlighted() {
            self.portraits.check(game);
            self.draw(game, highlight, now);
        } else {
            self.tiles.hide(game);
            self.go(game, now);
        }
    }

    /// Whether it is on the player's screen.
    pub(in crate::gameui) fn is_up(&self) -> bool {
        self.wheel.highlighted().is_some()
    }

    /// Tell a server that has a switcher, once a session, what this game can do of it.
    fn tell(&mut self, out: &mut Vec<ToServer>) {
        let announced = || {
            crate::platform::features::current()
                .is_some_and(|features| features.system(switcher::ANNOUNCED))
        };
        if !self.told && announced() {
            self.told = true;
            let shows = screen_text::possible();
            out.push(ToServer::UiSwitcherSupport { shows });
        }
    }

    /// The textures an entry needs, made as soon as it is there: ours, the server's pictures,
    /// and the portraits, one after another.
    fn prepare(&mut self, game: &Game, at: Option<[f32; 3]>, now: Instant) {
        let entries = !self.wheel.entries().is_empty();
        let owner = self.owner.is_some() || self.passing.is_some();
        if !entries && !owner && self.portraits.idle() {
            return;
        }
        let image = game.image();
        if !romevi_game::phone::picture_store_built(image) {
            return;
        }
        if entries && self.art.is_none() {
            let art = Art::put(image);
            if let Err(why) = &art {
                tracing::warn!("switcher: the game took none of its textures: {why}");
            }
            self.art = Some(art);
        }
        if let Some(name) = self.sent.keys().next().cloned()
            && let Some(png) = self.sent.remove(&name)
        {
            match put(game, &name, &png) {
                Ok(picture) => {
                    self.pictures.insert(name, picture);
                }
                Err(why) => tracing::warn!("switcher: a picture of the server's: {why}"),
            }
        }
        if let Some(at) = at {
            // The ones nearest to the highlight first: with many characters the last take a while.
            let around = self.wheel.around();
            let mut near: Vec<(usize, &Entry)> = self.wheel.entries().iter().enumerate().collect();
            near.sort_by_key(|(place, _)| place.abs_diff(around));
            let wanted: Vec<&Look> = near
                .into_iter()
                .filter(|(_, entry)| entry.picture.is_none())
                .filter_map(|(_, entry)| entry.look.as_ref())
                .chain(self.owner.as_ref())
                .collect();
            let passing = self.passing.as_ref();
            self.portraits.step(game, (&wanted, passing), at, now);
        }
    }

    /// The player's buttons. While it is up, the game's own use of them is held.
    fn buttons(&self, game: &Game) -> Buttons {
        let key = KEY.load(Ordering::Acquire);
        if self.wheel.highlighted().is_none() {
            return Buttons {
                key,
                ..Buttons::default()
            };
        }
        crate::gameui::hold_controls(game);
        for action in SHOULDERS_DO {
            // Only the action itself: the ones on the same button are read below.
            let held = [json!(PLAYER_CONTROLS), json!(action), json!(false)];
            game.run(native!("DISABLE_CONTROL_ACTION"), &held);
        }
        let pressed = |action: u32| {
            game.bool(
                native!("IS_CONTROL_JUST_PRESSED"),
                &[json!(PLAYER_CONTROLS), json!(action)],
            )
        };
        let next = pressed(NEXT);
        Buttons {
            key,
            previous: !next && SHOULDERS.into_iter().any(pressed),
            next,
            accept: pressed(ACCEPT),
            back: pressed(BACK),
        }
    }

    /// The picture an entry is shown with: the server's, the game's portrait, or the outline.
    fn picture(&self, entry: &Entry, art: &Art) -> Picture {
        let sent = entry.picture.as_ref();
        sent.and_then(|name| self.pictures.get(name).copied())
            .or_else(|| self.portraits.of(entry.look.as_ref()?))
            .unwrap_or(art.outline)
    }

    /// The characters around the highlighted one on the game's own tiles, or on a row of ours, and what a
    /// script asked for beside them.
    fn draw(&mut self, game: &Game, highlight: usize, now: Instant) {
        let Some(Ok(art)) = self.art else {
            return;
        };
        let entries = self.wheel.entries();
        let aspect = aspect(game);
        let visible = layout::visible(entries.len(), &self.options, aspect);
        self.first = first_shown(self.first, highlight, entries.len(), visible);
        let tiles: Vec<Tile> = entries
            .iter()
            .enumerate()
            .skip(self.first)
            .take(visible)
            .map(|(place, entry)| Tile {
                picture: self.picture(entry, &art),
                marked: place == highlight,
                locked: entry.locked.is_some(),
            })
            .collect();
        let ours = !self.tiles.show(game, &tiles);
        self.shade(now, true);
        let shown = Shown {
            entries: self.wheel.entries(),
            highlight,
            tiles: &tiles,
            options: self.options,
            shade: self.shade,
        };
        if ours {
            draw_row(game, &art, &shown, aspect);
        }
        crate::ingame::screen_text::draw_now(game, &layout::words(&shown, aspect));
        self.row = if ours { tiles } else { Vec::new() };
    }

    /// A row of ours on its way out, once the switcher is down.
    fn go(&mut self, game: &Game, now: Instant) {
        if self.shade <= 0.0 {
            return;
        }
        self.shade(now, false);
        let Some(Ok(art)) = self.art else {
            return;
        };
        let shown = Shown {
            entries: &[],
            highlight: 0,
            tiles: &self.row,
            options: self.options,
            shade: self.shade,
        };
        draw_row(game, &art, &shown, aspect(game));
        if self.shade <= 0.0 {
            self.row.clear();
        }
    }

    /// The shade a frame later: towards whole while it is `up`, towards nothing else.
    fn shade(&mut self, now: Instant, up: bool) {
        let before = self.drawn.replace(now);
        // The first frame of a new way begins at its own time, not at the last one's.
        let since = before.map_or(Duration::ZERO, |before| {
            now.saturating_duration_since(before).min(FADE / 4)
        });
        let step = since.as_secs_f32() / FADE.as_secs_f32();
        let to = if up { step } else { -step };
        self.shade = (self.shade + to).clamp(0.0, 1.0);
    }
}

/// The screen's width over its height.
fn aspect(game: &Game) -> f32 {
    game.float(native!("_GET_ASPECT_RATIO"), &[])
        .filter(|aspect| aspect.is_finite() && *aspect > 0.0)
        .unwrap_or(USUAL_ASPECT)
}

/// A row of tiles of ours.
fn draw_row(game: &Game, art: &Art, shown: &Shown, aspect: f32) {
    for block in &layout::blocks(shown, aspect) {
        let picture = match block.shows {
            Shows::White => art.white,
            Shows::Portrait(place) => shown.tiles[place].picture,
        };
        draw_block(game, picture, block);
    }
}

/// A PNG of the server's into the game's picture store.
fn put(game: &Game, name: &str, png: &[u8]) -> Result<Picture, String> {
    let (width, height, pixels) = romevi_game::phone::decode_picture(png)?;
    let name = format!("romevi_switcher_{name}");
    romevi_game::phone::put_picture(game.image(), &name, width, height, &pixels)
}

/// One whole picture in its box.
fn draw_block(game: &Game, picture: Picture, block: &Block) {
    let sprite = screen_text::Sprite {
        quad: screen_text::Quad {
            x: block.middle[0],
            y: block.middle[1],
            width: block.size[0],
            height: block.size[1],
            page: 0,
            uv: [0.0, 0.0, 1.0, 1.0],
        },
        colour: block.colour,
    };
    crate::ingame::screen_text::draw_sprite(game, picture, &sprite);
}
