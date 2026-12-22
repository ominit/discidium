use std::path::PathBuf;
use std::time::Duration;

use directories::ProjectDirs;
use discidium_dnd_idle::Settings as DndIdleSettings;
use serde::{Deserialize, Serialize};
use tracing::warn;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub compact: bool,
    pub show_members: bool,
    pub member_counts: bool,
    pub role_colors: bool,
    pub platform_indicators: bool,
    pub who_reacted: bool,
    pub desktop_notifications: bool,
    pub reply_pings: bool,
    pub typing_button: bool,
    pub silent_typing: bool,
    pub clean_links: bool,
    pub hide_file_names: bool,
    pub share_games: bool,
    pub game_button: bool,
    pub dnd_idle: bool,
    pub idle_minutes: u64,
    pub push_while_idle: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            compact: false,
            show_members: true,
            member_counts: false,
            role_colors: false,
            platform_indicators: false,
            who_reacted: false,
            desktop_notifications: true,
            reply_pings: true,
            typing_button: false,
            silent_typing: false,
            clean_links: false,
            hide_file_names: false,
            share_games: true,
            game_button: false,
            dnd_idle: false,
            idle_minutes: 10,
            push_while_idle: true,
        }
    }
}

impl Settings {
    const fn tidied(mut self) -> Self {
        self.typing_button |= self.silent_typing;
        self
    }

    pub fn dnd_idle(self) -> DndIdleSettings {
        DndIdleSettings {
            enabled: self.dnd_idle,
            idle_after: Duration::from_mins(self.idle_minutes.max(1)),
            push_while_idle: self.push_while_idle,
        }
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
            Ok(text) => serde_json::from_str(&text)
                .map(Settings::tidied)
                .unwrap_or_else(|error| {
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
