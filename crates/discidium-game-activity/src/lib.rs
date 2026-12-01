use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::{Value, json};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub application_id: String,
    pub name: String,
    executables: Vec<String>,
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

pub const fn os_key() -> &'static str {
    match std::env::consts::OS.as_bytes() {
        b"macos" => "darwin",
        b"windows" => "win32",
        _ => "linux",
    }
}

pub fn parse_detectable(json: &str, os: &str) -> serde_json::Result<Vec<Game>> {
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

fn normalize(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

pub fn find<'a>(games: &'a [Game], processes: &BTreeSet<String>) -> Option<&'a Game> {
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

pub fn running_processes() -> BTreeSet<String> {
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

pub fn activity(game: &Game, started_unix_ms: u64) -> Value {
    json!({
        "name": game.name,
        "type": 0,
        "application_id": game.application_id,
        "timestamps": {"start": started_unix_ms},
    })
}

#[cfg(test)]
mod tests;
