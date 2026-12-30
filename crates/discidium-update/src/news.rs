use std::cmp::Reverse;
use std::sync::{Mutex, PoisonError};

use jiff::Timestamp;
use serde_json::Value;

use crate::Release;

#[derive(Default)]
pub struct News {
    releases: Mutex<Vec<Release>>,
}

fn changes(notes: &str) -> Vec<String> {
    notes
        .lines()
        .map(|line| line.trim().trim_start_matches(['-', '*']).trim())
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn release(entry: &Value) -> Option<Release> {
    let text = |key: &str| entry.get(key).and_then(Value::as_str);
    let published = text("published").and_then(|at| at.parse::<Timestamp>().ok());
    Some(Release {
        version: text("version")?.to_owned(),
        published_ms: published.and_then(|at| at.as_millisecond().try_into().ok()),
        changes: text("notes").map(changes).unwrap_or_default(),
    })
}

impl News {
    pub fn publish(&self, manifest: &str, current: &str) {
        let manifest: Value = serde_json::from_str(manifest).unwrap_or_default();
        let history = manifest.pointer("/release/history");
        let mut releases: Vec<_> = history
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(release)
            .collect();
        if releases
            .iter()
            .all(|release| release.published_ms.is_some())
        {
            releases.sort_by_key(|release| Reverse(release.published_ms));
        }
        if let Some(installed) = releases
            .iter()
            .position(|release| release.version == current)
        {
            releases.truncate(installed);
        }
        *self.releases.lock().unwrap_or_else(PoisonError::into_inner) = releases;
    }

    pub fn up_to(&self, version: &str) -> Vec<Release> {
        let known: Vec<_> = self
            .releases
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .skip_while(|release| release.version != version)
            .cloned()
            .collect();
        if known.is_empty() {
            return vec![Release {
                version: version.to_owned(),
                ..Release::default()
            }];
        }
        known
    }
}

#[cfg(test)]
mod tests;
