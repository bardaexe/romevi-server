use super::*;

struct Engine {
    retired: Vec<u64>,
    fail_on: Option<u64>,
}

impl World for Engine {
    type Actor = u64;
    type Error = u64;

    fn spawn_player(&mut self, _: PlayerId, _: PlayerSpawn) -> Result<u64, u64> {
        unreachable!("this test only removes actors")
    }

    fn move_player(&mut self, _: u64, _: Transform) -> Result<(), u64> {
        unreachable!("this test only removes actors")
    }

    fn remove_player(&mut self, actor: u64) -> Result<(), u64> {
        if self.fail_on == Some(actor) {
            return Err(actor);
        }
        self.retired.push(actor);
        Ok(())
    }
}

#[test]
fn failed_removal_keeps_remaining_actors_for_retry() {
    // Given: three obsolete actors, with deletion of the second failing.
    let mut actors = Actors::default();
    for actor in 1..=3 {
        actors.players.insert(
            PlayerId(actor),
            Shown {
                actor,
                sample: Motion {
                    sequence: 1,
                    transform: None,
                },
            },
        );
    }
    let mut engine = Engine {
        retired: Vec::new(),
        fail_on: Some(2),
    };

    // When: world cleanup encounters the title's deletion error.
    let result = actors.disconnect(&mut engine);

    // Then: successful deletion stays retired; failed and unvisited handles remain.
    assert_eq!(result, Err(2));
    assert_eq!(engine.retired, vec![1]);
    assert_eq!(
        actors.players.keys().copied().collect::<Vec<_>>(),
        vec![PlayerId(2), PlayerId(3)]
    );
}
