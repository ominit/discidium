use super::*;

const DETECTABLE: &str = r#"[
  {"id": "1", "name": "Block Game", "executables": [
    {"name": "blockgame/bin/blockgame", "os": "linux"},
    {"name": "BlockGame.exe", "os": "win32"},
    {"name": "launcher", "os": "linux", "is_launcher": true}
  ]},
  {"id": "2", "name": "Windows Only", "executables": [{"name": "only.exe", "os": "win32"}]}
]"#;

fn processes(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn keeps_games_for_this_os() {
    let linux = parse_detectable(DETECTABLE, "linux").unwrap();
    assert_eq!(linux.len(), 1);
    let windows = parse_detectable(DETECTABLE, "win32").unwrap();
    assert_eq!(windows.len(), 2);
}

#[test]
fn matches_executable_paths() {
    let games = parse_detectable(DETECTABLE, "linux").unwrap();
    let running = processes(&["/usr/bin/bash", "/home/a/games/blockgame/bin/blockgame"]);
    assert_eq!(
        find(&games, &running).map(|game| game.name.as_str()),
        Some("Block Game")
    );
    assert_eq!(
        find(&games, &processes(&["/opt/notblockgame/bin/blockgame2"])),
        None
    );
    assert_eq!(find(&games, &processes(&["/usr/bin/launcher"])), None);
}

#[test]
fn matches_windows_names_case_insensitively() {
    let games = parse_detectable(DETECTABLE, "win32").unwrap();
    let running = processes(&["c:/games/blockgame.exe"]);
    assert_eq!(
        find(&games, &running).map(|game| game.application_id.as_str()),
        Some("1")
    );
}

#[test]
fn builds_a_playing_activity() {
    let games = parse_detectable(DETECTABLE, "linux").unwrap();
    let value = activity(games.first().unwrap(), 42);
    assert_eq!(value["type"], 0);
    assert_eq!(value["name"], "Block Game");
    assert_eq!(value["timestamps"]["start"], 42);
}

#[test]
fn lists_this_process() {
    assert!(!running_processes().is_empty());
}
