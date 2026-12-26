use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use directories::ProjectDirs;
use discidium_audio::Settings as AudioSettings;
use discidium_core::model::UserId;
use discidium_dnd_idle::Settings as DndIdleSettings;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::clock::TimeFormat;

pub const SIDEBAR_WIDTH: u16 = 248;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceSettings {
    pub input: Option<String>,
    pub output: Option<String>,
    pub input_volume: u16,
    pub output_volume: u16,
    pub sensitivity: Option<i8>,
    pub echo_cancellation: bool,
    pub noise_suppression: bool,
    pub automatic_gain: bool,
    pub sounds: bool,
    pub muted: bool,
    pub deafened: bool,
    pub volumes: BTreeMap<UserId, u16>,
    pub stream_volumes: BTreeMap<UserId, u16>,
    pub file_volume: u16,
    pub double_click_to_join: bool,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            input_volume: 100,
            output_volume: 100,
            sensitivity: None,
            echo_cancellation: true,
            noise_suppression: true,
            automatic_gain: true,
            sounds: true,
            muted: false,
            deafened: false,
            volumes: BTreeMap::new(),
            stream_volumes: BTreeMap::new(),
            file_volume: 100,
            double_click_to_join: false,
        }
    }
}

impl VoiceSettings {
    pub fn audio(&self, bitrate: i32, testing: bool, listen: bool) -> AudioSettings {
        let share = |percent: u16| f32::from(percent) / 100.0;
        let shares = |volumes: &BTreeMap<UserId, u16>| {
            let volumes = volumes.iter();
            volumes
                .map(|(user, percent)| (*user, share(*percent)))
                .collect()
        };
        AudioSettings {
            input: self.input.clone(),
            output: self.output.clone(),
            input_volume: share(self.input_volume),
            output_volume: share(self.output_volume),
            threshold: self.sensitivity.map(f32::from),
            echo_cancellation: self.echo_cancellation,
            noise_suppression: self.noise_suppression,
            automatic_gain: self.automatic_gain,
            muted: self.muted,
            deafened: self.deafened,
            volumes: shares(&self.volumes),
            stream_volumes: shares(&self.stream_volumes),
            file_volume: share(self.file_volume),
            bitrate,
            testing,
            listen,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub compact: bool,
    pub time_format: TimeFormat,
    pub show_members: bool,
    pub sidebar_width: u16,
    pub member_counts: bool,
    pub role_colors: bool,
    pub platform_indicators: bool,
    pub who_reacted: bool,
    pub media_links: bool,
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
    pub picker: crate::emoji::Habits,
    pub voice: VoiceSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            compact: false,
            time_format: TimeFormat::default(),
            show_members: true,
            sidebar_width: SIDEBAR_WIDTH,
            member_counts: false,
            role_colors: false,
            platform_indicators: false,
            who_reacted: false,
            media_links: false,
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
            picker: crate::emoji::Habits::default(),
            voice: VoiceSettings::default(),
        }
    }
}

impl Settings {
    fn tidied(mut self) -> Self {
        self.typing_button |= self.silent_typing;
        self
    }

    pub fn dnd_idle(&self) -> DndIdleSettings {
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
