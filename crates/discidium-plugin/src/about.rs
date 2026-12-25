use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct About {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub reach: Vec<Reach>,
    #[serde(default)]
    pub settings: Vec<Setting>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reach {
    Messages,
    Outgoing,
    Composer,
    #[serde(skip_deserializing)]
    Status,
    #[serde(skip_deserializing)]
    Notifications,
    #[serde(skip_deserializing)]
    Reactions,
    #[serde(skip_deserializing)]
    Site(String),
}

impl fmt::Display for Reach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Messages => f.write_str("read your messages"),
            Self::Outgoing => f.write_str("read and change messages before you send them"),
            Self::Composer => f.write_str("write in your message box"),
            Self::Status => f.write_str("set your status"),
            Self::Notifications => f.write_str("silence desktop notifications"),
            Self::Reactions => f.write_str("ask Discord who reacted"),
            Self::Site(site) => write!(f, "connect to {site}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Setting {
    pub key: String,
    pub label: String,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Kind {
    Toggle {
        default: bool,
    },
    Choice {
        default: String,
        options: Vec<Choice>,
    },
    Text {
        #[serde(default)]
        default: String,
        #[serde(default)]
        placeholder: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

impl Kind {
    fn default(&self) -> Value {
        match self {
            Self::Toggle { default } => Value::Bool(*default),
            Self::Choice { default, .. } | Self::Text { default, .. } => {
                Value::String(default.clone())
            }
        }
    }

    fn accepts(&self, value: &Value) -> bool {
        match self {
            Self::Toggle { .. } => value.is_boolean(),
            Self::Choice { options, .. } => value
                .as_str()
                .is_some_and(|value| options.iter().any(|option| option.value == value)),
            Self::Text { .. } => value.is_string(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Values(BTreeMap<String, Value>);

impl Values {
    pub fn is_on(&self, key: &str) -> bool {
        self.0.get(key).and_then(Value::as_bool).unwrap_or_default()
    }

    pub fn text(&self, key: &str) -> &str {
        self.0.get(key).and_then(Value::as_str).unwrap_or_default()
    }
}

impl About {
    pub fn values(&self, saved: &BTreeMap<String, Value>) -> Values {
        Values(
            self.settings
                .iter()
                .map(|setting| {
                    let value = saved
                        .get(&setting.key)
                        .filter(|value| setting.kind.accepts(value))
                        .cloned()
                        .unwrap_or_else(|| setting.kind.default());
                    (setting.key.clone(), value)
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests;
