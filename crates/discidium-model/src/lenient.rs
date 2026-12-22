use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

pub fn vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let items: Option<Vec<serde_json::Value>> = Option::deserialize(deserializer)?;
    Ok(items
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| T::deserialize(item).ok())
        .collect())
}

pub fn option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let item: Option<serde_json::Value> = Option::deserialize(deserializer)?;
    Ok(item.and_then(|item| T::deserialize(item).ok()))
}
