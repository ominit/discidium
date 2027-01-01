use super::*;

fn game(id: &str) -> Game {
    serde_json::from_value(serde_json::json!({
        "application_id": id, "name": format!("Game {id}"), "executables": [],
    }))
    .unwrap()
}

#[test]
fn keeps_the_start_time_while_the_same_game_runs() {
    let mut games = Games::default();
    assert!(!games.observe(None, 1));
    assert!(games.observe(Some(game("7")), 5));
    assert!(!games.observe(Some(game("7")), 9));
    assert_eq!(games.playing(), Some((&game("7"), 5)));
    assert!(games.observe(Some(game("8")), 12));
    assert_eq!(games.playing(), Some((&game("8"), 12)));
    assert_eq!(games.clock().get().to_string(), "0:00 elapsed");
    assert!(games.observe(None, 20));
    assert_eq!(games.playing(), None);
}
