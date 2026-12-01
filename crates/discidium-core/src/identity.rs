use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use discidium_model::gateway::{Identify, PresenceUpdate};
use serde_json::{Value, json};

use crate::{Account, AccountKind};

const USER_CAPABILITIES: u64 = 16_381;
const BOT_INTENTS: u64 = (1 << 0) | (1 << 9) | (1 << 11) | (1 << 12) | (1 << 14) | (1 << 15);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientProperties {
    pub os: String,
    pub browser: String,
    pub browser_version: String,
    pub user_agent: String,
    pub system_locale: String,
    pub client_build_number: u64,
}

impl Default for ClientProperties {
    fn default() -> Self {
        let browser_version = "142.0.0.0";
        let (os, platform) = match std::env::consts::OS {
            "macos" => ("Mac OS X", "Macintosh; Intel Mac OS X 10_15_7"),
            "windows" => ("Windows", "Windows NT 10.0; Win64; x64"),
            _ => ("Linux", "X11; Linux x86_64"),
        };
        Self {
            os: os.to_owned(),
            browser: "Chrome".to_owned(),
            browser_version: browser_version.to_owned(),
            user_agent: format!(
                "Mozilla/5.0 ({platform}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{browser_version} Safari/537.36"
            ),
            system_locale: "en-US".to_owned(),
            client_build_number: 470_000,
        }
    }
}

impl ClientProperties {
    pub fn user_json(&self) -> Value {
        json!({
            "os": self.os,
            "browser": self.browser,
            "device": "",
            "system_locale": self.system_locale,
            "browser_user_agent": self.user_agent,
            "browser_version": self.browser_version,
            "os_version": "",
            "referrer": "",
            "referring_domain": "",
            "referrer_current": "",
            "referring_domain_current": "",
            "release_channel": "stable",
            "client_build_number": self.client_build_number,
            "client_event_source": null,
        })
    }

    pub fn super_properties(&self) -> String {
        STANDARD.encode(self.user_json().to_string())
    }

    pub fn identify(&self, account: &Account, presence: Option<PresenceUpdate>) -> Identify {
        match account.kind {
            AccountKind::User => Identify {
                token: account.token.clone(),
                properties: self.user_json(),
                capabilities: Some(USER_CAPABILITIES),
                intents: None,
                presence,
                compress: false,
                large_threshold: None,
                client_state: Some(json!({"guild_versions": {}})),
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
            },
        }
    }
}

#[cfg(test)]
mod tests;
