use std::path::PathBuf;
use std::time::Duration;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use tracing::warn;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub silent_typing: bool,
    pub platform_indicators: bool,
    pub share_games: bool,
    pub dnd_idle: bool,
    pub idle_minutes: u64,
    pub push_while_idle: bool,
    pub compact: bool,
    pub desktop_notifications: bool,
    pub show_members: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            silent_typing: false,
            platform_indicators: false,
            share_games: true,
            dnd_idle: false,
            idle_minutes: 10,
            push_while_idle: true,
            compact: false,
            desktop_notifications: true,
            show_members: true,
        }
    }
}

impl Settings {
    pub fn idle_after(self) -> Duration {
        Duration::from_mins(self.idle_minutes.max(1))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Store {
    path: Option<PathBuf>,
}

impl Store {
    pub fn system() -> Self {
        Self {
            path: ProjectDirs::from("", "", "discidium")
                .map(|dirs| dirs.config_dir().join("settings.json")),
        }
    }

    pub const fn at(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    pub fn load(&self) -> Settings {
        let Some(path) = &self.path else {
            return Settings::default();
        };
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
                warn!(%error, path = %path.display(), "ignoring unreadable settings");
                Settings::default()
            }),
            Err(_missing) => Settings::default(),
        }
    }

    pub fn save(&self, settings: &Settings) {
        let Some(path) = &self.path else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                let text = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
                std::fs::write(path, text)
            });
        if let Err(error) = written {
            warn!(%error, path = %path.display(), "could not save settings");
        }
    }
}

#[cfg(test)]
mod tests;
