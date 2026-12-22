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

mod list {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use axum::Router;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::get;

    use super::*;

    static ASKED: Mutex<Vec<Option<String>>> = Mutex::new(Vec::new());
    static BROKEN: AtomicBool = AtomicBool::new(false);

    async fn list(headers: HeaderMap) -> axum::response::Response {
        let etag = headers
            .get("if-none-match")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        ASKED.lock().unwrap().push(etag.clone());
        if BROKEN.load(Ordering::Relaxed) {
            return StatusCode::BAD_GATEWAY.into_response();
        }
        if etag.as_deref() == Some("\"one\"") {
            return StatusCode::NOT_MODIFIED.into_response();
        }
        let body = json!([{
            "id": "1", "name": "Block Game",
            "executables": [{"name": "blockgame", "os": os_key()}],
        }]);
        ([("etag", "\"one\"")], body.to_string()).into_response()
    }

    #[tokio::test]
    async fn downloads_the_list_once_and_then_only_asks_for_changes() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/games", listener.local_addr().unwrap());
        tokio::spawn(async move {
            axum::serve(listener, Router::new().route("/games", get(list)))
                .await
                .unwrap();
        });
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nested").join("games.json");
        let transport = Transport::bot().unwrap();
        let first = game_list(&transport, &url, Some(&file)).await.unwrap();
        assert_eq!(first.first().unwrap().name, "Block Game");
        let second = game_list(&transport, &url, Some(&file)).await.unwrap();
        assert_eq!(second, first);
        BROKEN.store(true, Ordering::Relaxed);
        let offline = game_list(&transport, &url, Some(&file)).await.unwrap();
        assert_eq!(offline, first);
        assert!(game_list(&transport, &url, None).await.is_err());
        let saved = Some("\"one\"".to_owned());
        assert_eq!(*ASKED.lock().unwrap(), [None, saved.clone(), saved, None]);
    }
}
