use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use discidium_model::Status;
use discidium_model::gateway::{Identify, PresenceUpdate};
use discidium_net::{browser_user_agent, browser_version};
use serde::Serialize;
use serde_json::{Value, json};

use crate::session::now_ms;
use crate::{Account, AccountKind, Liveness};

const GUILDS: u64 = 1 << 0;
const EXPRESSIONS: u64 = 1 << 3;
const MODERATION: u64 = 1 << 2;
const INVITES: u64 = 1 << 6;
const VOICE_STATES: u64 = 1 << 7;
const MESSAGES: u64 = 1 << 9;
const REACTIONS: u64 = 1 << 10;
const TYPING: u64 = 1 << 11;
const DIRECT_MESSAGES: u64 = 1 << 12;
const DIRECT_REACTIONS: u64 = 1 << 13;
const DIRECT_TYPING: u64 = 1 << 14;
const MESSAGE_CONTENT: u64 = 1 << 15;
const POLLS: u64 = 1 << 24;
const DIRECT_POLLS: u64 = 1 << 25;
const USER_CAPABILITIES: u64 = 30_717;
const BOT_INTENTS: u64 = GUILDS
    | EXPRESSIONS
    | MODERATION
    | INVITES
    | VOICE_STATES
    | MESSAGES
    | REACTIONS
    | TYPING
    | DIRECT_MESSAGES
    | DIRECT_REACTIONS
    | DIRECT_TYPING
    | MESSAGE_CONTENT
    | POLLS
    | DIRECT_POLLS;
const FALLBACK_BUILD_NUMBER: u64 = 698_700;
const BOT_USER_AGENT: &str = "DiscordBot (https://github.com/ominit/discidium, 0.1.0)";
const CLEAN_LAUNCH_MASK: u128 = 0xff7f_efef_f7ef_f7ff_df7e_ffbf_feff_f7ff;
const DEFAULT_LOCALE: &str = "en-US";
const DISCORD_LOCALES: &[&str] = &[
    "en-US", "en-GB", "bg", "cs", "da", "de", "el", "es-ES", "es-419", "fi", "fr", "hi", "hr",
    "hu", "id", "it", "ja", "ko", "lt", "nl", "no", "pl", "pt-BR", "ro", "ru", "sv-SE", "th", "tr",
    "uk", "vi", "zh-CN", "zh-TW",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientProperties {
    pub os: String,
    pub os_version: String,
    pub browser: String,
    pub browser_version: String,
    pub user_agent: String,
    pub system_locale: String,
    pub timezone: Option<String>,
    pub client_build_number: u64,
    pub launch_id: String,
    pub launch_signature: String,
    pub installation_id: Option<String>,
}

#[derive(Serialize)]
struct WebProperties<'a> {
    os: &'a str,
    browser: &'a str,
    device: &'a str,
    device_model_name: &'a str,
    system_locale: &'a str,
    has_client_mods: bool,
    browser_user_agent: &'a str,
    browser_version: &'a str,
    os_version: &'a str,
    referrer: &'a str,
    referring_domain: &'a str,
    referrer_current: &'a str,
    referring_domain_current: &'a str,
    release_channel: &'a str,
    client_build_number: u64,
    client_event_source: Option<&'a str>,
    client_launch_id: &'a str,
    launch_signature: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    client_heartbeat_session_id: Option<String>,
    client_app_state: &'static str,
}

impl ClientProperties {
    pub fn discord_locale(&self) -> &'static str {
        discord_locale(&self.system_locale)
    }

    pub fn detect() -> Self {
        let (os, os_version) = match std::env::consts::OS {
            "macos" => ("Mac OS X", "10.15.7"),
            "windows" => ("Windows", "10"),
            _ => ("Linux", ""),
        };
        Self {
            os: os.to_owned(),
            os_version: os_version.to_owned(),
            browser: "Chrome".to_owned(),
            browser_version: browser_version().to_owned(),
            user_agent: browser_user_agent().to_owned(),
            system_locale: sys_locale::get_locale()
                .and_then(|locale| browser_locale(&locale))
                .unwrap_or_else(|| DEFAULT_LOCALE.to_owned()),
            timezone: jiff::tz::TimeZone::system().iana_name().map(str::to_owned),
            client_build_number: FALLBACK_BUILD_NUMBER,
            launch_id: random_uuid(),
            launch_signature: uuid(random_uuid_bits() & CLEAN_LAUNCH_MASK),
            installation_id: None,
        }
    }

    fn web(&self, liveness: &Liveness) -> WebProperties<'_> {
        WebProperties {
            os: &self.os,
            browser: &self.browser,
            device: "",
            device_model_name: "",
            system_locale: &self.system_locale,
            has_client_mods: false,
            browser_user_agent: &self.user_agent,
            browser_version: &self.browser_version,
            os_version: &self.os_version,
            referrer: "",
            referring_domain: "",
            referrer_current: "",
            referring_domain_current: "",
            release_channel: "stable",
            client_build_number: self.client_build_number,
            client_event_source: None,
            client_launch_id: &self.launch_id,
            launch_signature: &self.launch_signature,
            client_heartbeat_session_id: liveness.session_id(now_ms()),
            client_app_state: liveness.app_state(),
        }
    }

    pub fn accept_language(&self) -> String {
        let locale = self.system_locale.as_str();
        let language = locale.split('-').next().unwrap_or(locale);
        let mut wanted = vec![locale, language];
        if language != "en" {
            wanted.extend([DEFAULT_LOCALE, "en"]);
        }
        wanted.dedup();
        wanted
            .iter()
            .enumerate()
            .map(|(index, name)| match index {
                0 => (*name).to_owned(),
                index => format!("{name};q=0.{}", 10 - index),
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn headers(
        &self,
        kind: AccountKind,
        liveness: &Liveness,
    ) -> serde_json::Result<Vec<(&'static str, String)>> {
        if kind == AccountKind::Bot {
            return Ok(vec![("user-agent", BOT_USER_AGENT.to_owned())]);
        }
        let mut headers = vec![
            ("x-debug-options", "bugReporterEnabled".to_owned()),
            (
                "x-super-properties",
                STANDARD.encode(serde_json::to_string(&self.web(liveness))?),
            ),
            ("x-discord-locale", self.discord_locale().to_owned()),
        ];
        if let Some(timezone) = &self.timezone {
            headers.push(("x-discord-timezone", timezone.clone()));
        }
        if let Some(installation) = &self.installation_id {
            headers.push(("x-installation-id", installation.clone()));
        }
        Ok(headers)
    }

    fn gateway_properties(&self, liveness: &Liveness) -> serde_json::Result<Value> {
        let mut properties = serde_json::to_value(self.web(liveness))?;
        if let Some(properties) = properties.as_object_mut() {
            properties.insert("is_fast_connect".to_owned(), json!(false));
            properties.insert("gateway_connect_reasons".to_owned(), json!("COLD_START"));
            if let Some(installation) = &self.installation_id {
                properties.insert("installation_id".to_owned(), json!(installation));
            }
        }
        Ok(properties)
    }

    pub fn identify(
        &self,
        account: &Account,
        presence: Option<PresenceUpdate>,
        liveness: &Liveness,
    ) -> serde_json::Result<Identify> {
        Ok(match account.kind {
            AccountKind::User => Identify {
                token: account.token.clone(),
                properties: self.gateway_properties(liveness)?,
                capabilities: Some(USER_CAPABILITIES),
                intents: None,
                presence: Some(presence.unwrap_or(PresenceUpdate {
                    status: Status::Unknown,
                    since: Some(0),
                    activities: Vec::new(),
                    afk: false,
                })),
                compress: false,
                large_threshold: None,
                client_state: Some(json!({"guild_versions": {}})),
                qos_token: None,
            },
            AccountKind::Bot => Identify {
                token: account.token.clone(),
                properties: json!({
                    "os": std::env::consts::OS,
                    "browser": "discidium",
                    "device": "discidium",
                }),
                capabilities: None,
                intents: Some(BOT_INTENTS),
                presence,
                compress: false,
                large_threshold: Some(250),
                client_state: None,
                qos_token: None,
            },
        })
    }
}

fn browser_locale(system: &str) -> Option<String> {
    let mut parts = system.split(['-', '_', '.', '@']);
    let language = parts
        .next()
        .filter(|part| {
            matches!(part.len(), 2 | 3) && part.chars().all(|c| c.is_ascii_alphabetic())
        })?
        .to_ascii_lowercase();
    let region = parts.find(|part| {
        (part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic()))
            || (part.len() == 3 && part.chars().all(|c| c.is_ascii_digit()))
    });
    Some(match region {
        Some(region) => format!("{language}-{}", region.to_ascii_uppercase()),
        None => language,
    })
}

fn discord_locale(browser: &str) -> &'static str {
    let language = match browser.split('-').next().unwrap_or_default() {
        "nb" | "nn" => "no",
        language => language,
    };
    DISCORD_LOCALES
        .iter()
        .find(|locale| **locale == browser)
        .or_else(|| {
            DISCORD_LOCALES
                .iter()
                .find(|locale| locale.split('-').next() == Some(language))
        })
        .copied()
        .unwrap_or(DEFAULT_LOCALE)
}

fn random_uuid_bits() -> u128 {
    (fastrand::u128(..) & !(0xf << 76) & !(0x3 << 62)) | (0x4 << 76) | (0x2 << 62)
}

pub fn random_uuid() -> String {
    uuid(random_uuid_bits())
}

fn uuid(bits: u128) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        bits >> 96,
        (bits >> 80) & 0xffff,
        (bits >> 64) & 0xffff,
        (bits >> 48) & 0xffff,
        bits & 0xffff_ffff_ffff
    )
}

#[cfg(test)]
mod tests;
