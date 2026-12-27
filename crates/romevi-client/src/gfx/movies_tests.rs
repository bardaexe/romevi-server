// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use serde_json::json;

/// A player that writes down what it was asked, and holds what was set.
#[derive(Default)]
struct Fake {
    said: Vec<String>,
    made: u32,
    screen: [u32; 2],
    /// The render thread draws nothing, so it lets go of no movie.
    no_draws: bool,
}

/// A movie of the fake player: its number and what it holds.
struct FakeMovie {
    number: u32,
    held: BTreeMap<String, Value>,
}

impl Player for Fake {
    type Movie = FakeMovie;
    fn make(
        &mut self,
        file: &str,
        _: &Arc<[u8]>,
        place: &calls::Place,
    ) -> Result<FakeMovie, String> {
        self.made += 1;
        self.said
            .push(format!("make {} {file} {}", self.made, place.order));
        Ok(FakeMovie {
            number: self.made,
            held: BTreeMap::new(),
        })
    }
    fn place(&mut self, movie: &mut FakeMovie, place: &calls::Place) -> Result<(), String> {
        self.said
            .push(format!("place {} {}", movie.number, place.rect[0]));
        Ok(())
    }
    fn show(&mut self, movie: &mut FakeMovie, shown: bool) -> Result<(), String> {
        self.said.push(format!("show {} {shown}", movie.number));
        Ok(())
    }
    fn set(&mut self, movie: &mut FakeMovie, path: &str, value: &Value) -> Result<(), String> {
        self.said
            .push(format!("set {} {path} {value}", movie.number));
        movie.held.insert(path.to_owned(), value.clone());
        Ok(())
    }
    fn get(&mut self, movie: &mut FakeMovie, path: &str) -> Result<Value, String> {
        Ok(movie.held.get(path).cloned().unwrap_or(Value::Null))
    }
    fn call(&mut self, movie: &mut FakeMovie, path: &str, args: &[Value]) -> Result<Value, String> {
        self.said
            .push(format!("call {} {path} {}", movie.number, args.len()));
        Ok(json!(args.len()))
    }
    fn advance(&mut self, _: &mut FakeMovie, _: f32) -> Result<(), String> {
        Ok(())
    }
    fn unlist(&mut self, movie: &mut FakeMovie) {
        self.said.push(format!("unlist {}", movie.number));
    }
    fn shut_down(&mut self, movie: &mut FakeMovie) {
        self.said.push(format!("shut down {}", movie.number));
    }
    fn is_shut_down(&mut self, _: &mut FakeMovie) -> bool {
        !self.no_draws
    }
    fn release(&mut self, movie: FakeMovie) {
        self.said.push(format!("release {}", movie.number));
    }
    fn screen(&self) -> [u32; 2] {
        self.screen
    }
}

fn place(x: f64) -> calls::Place {
    calls::Place {
        rect: [x, 0.5, 0.2, 0.1],
        order: 0,
    }
}

fn movies() -> Movies<Fake> {
    let mut movies = Movies::new(Fake::default());
    let bytes: Arc<[u8]> = Arc::from(&b"GFX"[..]);
    movies.files("hud", BTreeMap::from([("speed.gfx".to_owned(), bytes)]));
    movies
}

/// What the player was asked since the last look.
fn said(movies: &mut Movies<Fake>) -> Vec<String> {
    std::mem::take(&mut movies.player.said)
}

#[test]
fn a_movie_is_made_driven_and_released_frames_after_its_deletion() {
    let mut movies = movies();
    movies.create("hud", 1, "speed.gfx", place(0.8)).unwrap();
    movies.set("hud", 1, "speed.text", json!("88")).unwrap();
    assert_eq!(movies.get("hud", 1, "speed.text").unwrap(), json!("88"));
    assert_eq!(
        movies
            .call("hud", 1, "needle.gotoAndStop", &[json!(4)])
            .unwrap(),
        json!(1)
    );
    movies.place("hud", 1, place(0.1)).unwrap();
    movies.show("hud", 1, false).unwrap();
    assert_eq!(
        said(&mut movies),
        [
            "make 1 speed.gfx 0",
            "set 1 speed.text \"88\"",
            "call 1 needle.gotoAndStop 1",
            "place 1 0.1",
            "show 1 false",
        ]
    );
    // Another resource's, or an unknown file.
    assert!(
        movies
            .set("other", 1, "a", json!(1))
            .unwrap_err()
            .contains("deleted")
    );
    assert!(
        movies
            .create("hud", 2, "none.gfx", place(0.0))
            .unwrap_err()
            .contains("none.gfx")
    );
    assert!(!movies.delete("other", 1));
    assert!(movies.delete("hud", 1));
    assert!(!movies.delete("hud", 1));
    assert_eq!(said(&mut movies), ["shut down 1"]);
    for _ in 0..=RELEASE_AFTER {
        movies.tick(0.016);
    }
    assert_eq!(said(&mut movies), ["unlist 1", "release 1"]);
    assert_eq!(movies.counts(), (0, 0));
}

#[test]
fn a_movie_takes_a_bounded_number_of_calls_a_frame() {
    let mut movies = movies();
    movies.create("hud", 1, "speed.gfx", place(0.8)).unwrap();
    for _ in 0..limits::CALLS_PER_FRAME {
        movies.set("hud", 1, "a", json!(1)).unwrap();
    }
    assert!(
        movies
            .set("hud", 1, "a", json!(1))
            .unwrap_err()
            .contains("calls a frame")
    );
    movies.tick(0.016);
    assert!(movies.set("hud", 1, "a", json!(1)).is_ok());
}

/// The game's own release waits for the render thread: one before it let go stops the game.
#[test]
fn a_movie_the_render_thread_still_has_is_never_released() {
    let mut movies = movies();
    movies.create("hud", 1, "speed.gfx", place(0.8)).unwrap();
    movies.player.no_draws = true;
    said(&mut movies);
    assert!(movies.delete("hud", 1));
    for _ in 0..RELEASE_AFTER * 10 {
        movies.tick(0.016);
    }
    assert_eq!(said(&mut movies), ["shut down 1"]);
    assert_eq!(movies.counts(), (0, 1));
    movies.player.no_draws = false;
    movies.tick(0.016);
    assert_eq!(said(&mut movies), ["unlist 1"]);
    for _ in 0..RELEASE_AFTER {
        movies.tick(0.016);
    }
    assert_eq!(said(&mut movies), ["release 1"]);
    assert_eq!(movies.counts(), (0, 0));
}

#[test]
fn a_rebuilt_ui_makes_every_movie_again_with_what_was_asked_of_it() {
    let mut movies = movies();
    movies.create("hud", 1, "speed.gfx", place(0.8)).unwrap();
    movies.set("hud", 1, "speed.text", json!("88")).unwrap();
    movies.set("hud", 1, "unit.text", json!("km/h")).unwrap();
    movies.set("hud", 1, "speed.text", json!("90")).unwrap();
    movies.show("hud", 1, false).unwrap();
    said(&mut movies);
    movies.player.screen = [1920, 1080];
    movies.tick(0.016);
    assert_eq!(
        said(&mut movies),
        [
            "shut down 1",
            "make 2 speed.gfx 0",
            "show 2 false",
            "set 2 speed.text \"90\"",
            "set 2 unit.text \"km/h\"",
            "unlist 1",
        ]
    );
    assert_eq!(movies.get("hud", 1, "speed.text").unwrap(), json!("90"));
    assert_eq!(movies.counts(), (1, 1));
}

#[test]
fn a_movie_asked_for_before_its_files_came_is_made_once_they_are_here() {
    let mut movies = Movies::new(Fake::default());
    for _ in 0..2 {
        assert_eq!(movies.create("hud", 1, "speed.gfx", place(0.8)), Ok(false));
    }
    assert!(said(&mut movies).is_empty());
    assert_eq!(movies.counts(), (0, 0));
    let bytes: Arc<[u8]> = Arc::from(&b"GFX"[..]);
    movies.files("hud", BTreeMap::from([("speed.gfx".to_owned(), bytes)]));
    assert_eq!(movies.create("hud", 1, "speed.gfx", place(0.8)), Ok(true));
    assert_eq!(said(&mut movies), ["make 1 speed.gfx 0"]);
    // Here, but without that movie; and a resource that has no files at all.
    movies.files("pages", BTreeMap::new());
    for (resource, file) in [("hud", "none.gfx"), ("pages", "speed.gfx")] {
        let why = movies.create(resource, 2, file, place(0.8)).unwrap_err();
        assert!(why.contains("has no game movie"), "{why}");
    }
}

#[test]
fn a_stopped_resource_s_movies_and_files_go() {
    let mut movies = movies();
    movies.create("hud", 1, "speed.gfx", place(0.8)).unwrap();
    assert_eq!(movies.resources(), ["hud"]);
    movies.forget("hud");
    assert_eq!(movies.counts(), (0, 1));
    assert!(movies.resources().is_empty());
    // Its files are gone with it, as before they came.
    assert_eq!(movies.create("hud", 2, "speed.gfx", place(0.8)), Ok(false));
    for id in 1..=limits::PER_GAME as u32 {
        movies.files(
            "hud",
            BTreeMap::from([("speed.gfx".to_owned(), Arc::from(&b"GFX"[..]))]),
        );
        movies
            .create("hud", id + 10, "speed.gfx", place(0.8))
            .unwrap();
    }
    assert!(
        movies
            .create("hud", 99, "speed.gfx", place(0.8))
            .unwrap_err()
            .contains("at most")
    );
}
