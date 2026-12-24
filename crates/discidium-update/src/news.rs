use std::sync::{Mutex, PoisonError};

#[derive(Default)]
pub struct News {
    latest: Mutex<Option<(String, Vec<String>)>>,
}

impl News {
    pub fn publish(&self, version: &str, notes: &str) {
        let changes = notes
            .lines()
            .map(|line| line.trim().trim_start_matches(['-', '*']).trim())
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((version.to_owned(), changes));
    }

    pub fn about(&self, version: &str) -> Vec<String> {
        self.latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|(latest, _)| latest == version)
            .map(|(_, changes)| changes.clone())
            .unwrap_or_default()
    }
}
