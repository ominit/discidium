use super::*;

fn games() -> Games {
    let mut games = Games::default();
    games.detectable(
        parse_detectable(
            r#"[{"id": "7", "name": "Block Game", "executables": [{"name": "blockgame", "os": "linux"}, {"name": "blockgame", "os": "darwin"}, {"name": "blockgame", "os": "win32"}]}]"#,
            os_key(),
        )
        .unwrap(),
    );
    games
}

fn running(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn shares_the_game_while_it_runs() {
    let mut games = games();
    assert!(!games.observe(&running(&["/usr/bin/bash"]), 1));
    assert!(games.observe(&running(&["/opt/blockgame"]), 5));
    assert_eq!(games.playing(), Some("Block Game"));
    assert_eq!(
        games.activities().first().unwrap()["timestamps"]["start"],
        5
    );
    assert!(!games.observe(&running(&["/opt/blockgame"]), 9));
    assert!(games.observe(&running(&[]), 10));
    assert!(games.activities().is_empty());
}

#[test]
fn hides_the_game_when_sharing_is_off() {
    let mut games = games();
    games.observe(&running(&["/opt/blockgame"]), 5);
    games.sharing = false;
    assert!(games.activities().is_empty());
    assert_eq!(games.playing(), Some("Block Game"));
}
