use std::collections::BTreeSet;
use std::path::Path;

use discidium_net::Transport;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tracing::{debug, warn};

use crate::{Error, Session};

pub const GAME_LIST_URL: &str = "https://cdn.discordapp.com/detectables/games-v1.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub application_id: String,
    pub name: String,
    executables: Vec<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct SavedList {
    etag: String,
    games: Vec<Game>,
}

#[derive(Deserialize)]
struct Executable {
    name: String,
    #[serde(default)]
    os: String,
    #[serde(default)]
    is_launcher: bool,
}

#[derive(Deserialize)]
struct Detectable {
    id: String,
    name: String,
    #[serde(default)]
    executables: Vec<Executable>,
}

const fn os_key() -> &'static str {
    match std::env::consts::OS.as_bytes() {
        b"macos" => "darwin",
        b"windows" => "win32",
        _ => "linux",
    }
}

fn parse_detectable(json: &str, os: &str) -> serde_json::Result<Vec<Game>> {
    let detectable: Vec<Detectable> = serde_json::from_str(json)?;
    Ok(detectable
        .into_iter()
        .filter_map(|app| {
            let executables: Vec<String> = app
                .executables
                .into_iter()
                .filter(|executable| executable.os == os && !executable.is_launcher)
                .map(|executable| normalize(&executable.name))
                .collect();
            (!executables.is_empty()).then_some(Game {
                application_id: app.id,
                name: app.name,
                executables,
            })
        })
        .collect())
}

pub async fn game_list(
    transport: &Transport,
    url: &str,
    file: Option<&Path>,
) -> Result<Vec<Game>, Error> {
    let saved = read_saved(file).await;
    let mut request = transport.data(url);
    if let Some(saved) = &saved {
        request = request.header("if-none-match", &saved.etag);
    }
    let response = match (request.send().await, saved) {
        (Ok(response), Some(saved)) if !response.status().is_success() => {
            debug!(status = %response.status(), "using the saved game list");
            return Ok(saved.games);
        }
        (Err(error), Some(saved)) => {
            debug!(%error, "using the saved game list");
            return Ok(saved.games);
        }
        (response, _) => response?.error_for_status()?,
    };
    let etag = response
        .headers()
        .get("etag")
        .and_then(|etag| etag.to_str().ok())
        .map(str::to_owned);
    let body = response.text().await?;
    let games = parse_detectable(&body, os_key()).map_err(Error::GameList)?;
    if let (Some(etag), Some(file)) = (etag, file) {
        let saved = SavedList { etag, games };
        if let Err(error) = write_saved(file, &saved).await {
            warn!(%error, "could not save the game list");
        }
        return Ok(saved.games);
    }
    Ok(games)
}

async fn read_saved(file: Option<&Path>) -> Option<SavedList> {
    let text = tokio::fs::read_to_string(file?).await.ok()?;
    serde_json::from_str(&text).ok()
}

async fn write_saved(file: &Path, saved: &SavedList) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    tokio::fs::write(file, serde_json::to_vec(saved)?).await
}

pub fn running_game(games: &[Game]) -> Option<Game> {
    find(games, &running_processes()).cloned()
}

impl Session {
    pub fn report_presence(&self, playing: Option<(&Game, u64)>) -> Result<(), Error> {
        let (saved, custom) = {
            let cache = self.cache();
            (
                cache.saved_status(),
                cache.settings().custom_activity(crate::session::now_ms()),
            )
        };
        let game = playing.map(|(game, started)| activity(game, started));
        self.update_presence(|presence| {
            if let Some(status) = saved {
                presence.status = status;
            }
            presence.activities = custom.into_iter().chain(game).collect();
        })
    }
}

fn normalize(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

fn find<'a>(games: &'a [Game], processes: &BTreeSet<String>) -> Option<&'a Game> {
    games.iter().find(|game| {
        game.executables.iter().any(|executable| {
            processes.iter().any(|process| {
                process == executable
                    || process
                        .strip_suffix(executable.as_str())
                        .is_some_and(|prefix| prefix.ends_with('/'))
            })
        })
    })
}

fn running_processes() -> BTreeSet<String> {
    let Ok(mut system) = System::new() else {
        return BTreeSet::new();
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    system
        .processes()
        .values()
        .map(|process| {
            process.exe().map_or_else(
                || normalize(&process.name().to_string_lossy()),
                |exe| normalize(&exe.to_string_lossy()),
            )
        })
        .collect()
}

fn activity(game: &Game, started_unix_ms: u64) -> Value {
    json!({
        "name": game.name,
        "type": 0,
        "application_id": game.application_id,
        "timestamps": {"start": started_unix_ms},
    })
}

#[cfg(test)]
mod tests;
