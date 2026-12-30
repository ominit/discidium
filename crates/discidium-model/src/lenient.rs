use serde::de::{DeserializeOwned, SeqAccess};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

pub fn vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let items: Option<Vec<serde_json::Value>> = Option::deserialize(deserializer)?;
    Ok(entries(items.unwrap_or_default()))
}

fn entries<T: DeserializeOwned>(items: Vec<serde_json::Value>) -> Vec<T> {
    items
        .into_iter()
        .filter_map(|item| T::deserialize(item).ok())
        .collect()
}

pub fn nested_vec<'de, D, T>(deserializer: D) -> Result<Vec<Vec<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let groups: Option<Vec<serde_json::Value>> = Option::deserialize(deserializer)?;
    Ok(groups
        .unwrap_or_default()
        .into_iter()
        .map(|group| {
            if let serde_json::Value::Array(items) = group {
                entries(items)
            } else {
                Vec::new()
            }
        })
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

pub fn text_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let Some(array) = Option::<Box<RawValue>>::deserialize(deserializer)? else {
        return Ok(Vec::new());
    };
    if let Ok(items) = serde_json::from_str(array.get()) {
        return Ok(items);
    }
    let items: Vec<&RawValue> =
        serde_json::from_str(array.get()).map_err(serde::de::Error::custom)?;
    Ok(items.into_iter().filter_map(from_text).collect())
}

pub fn text_seq<'de, A, T>(mut seq: A) -> Result<Vec<T>, A::Error>
where
    A: SeqAccess<'de>,
    T: DeserializeOwned,
{
    let mut items = Vec::new();
    while let Some(item) = seq.next_element::<Box<RawValue>>()? {
        items.extend(from_text(&item));
    }
    Ok(items)
}

fn from_text<T: DeserializeOwned>(item: &RawValue) -> Option<T> {
    serde_json::from_str(item.get()).ok()
}

pub fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}
