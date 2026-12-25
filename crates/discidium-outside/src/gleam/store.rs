use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::compile::Modules;
use super::source::Source;

pub struct Store {
    path: PathBuf,
    key: String,
}

#[derive(Serialize, Deserialize)]
struct Saved<M> {
    key: String,
    sum: String,
    modules: M,
}

fn hex(hasher: Sha256) -> String {
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn sum(modules: &Modules) -> String {
    let mut hasher = Sha256::new();
    for text in modules.iter().flat_map(|(name, code)| [name, code]) {
        hasher.update(text.len().to_le_bytes());
        hasher.update(text);
    }
    hex(hasher)
}

impl Store {
    pub fn new(cache: &Path, folder: &Path, sources: &[Source]) -> Self {
        let mut key = Sha256::new();
        key.update(env!("SOURCE_KEY"));
        key.update(gleam_core::version::COMPILER_VERSION);
        for text in sources
            .iter()
            .flat_map(|source| [&source.name, &source.code])
        {
            key.update(text.len().to_le_bytes());
            key.update(text);
        }
        let mut name = Sha256::new();
        name.update(folder.as_os_str().as_encoded_bytes());
        Self {
            path: cache.join(format!("{}.json", hex(name))),
            key: hex(key),
        }
    }

    pub fn load(&self) -> Option<Modules> {
        let saved: Saved<Modules> =
            serde_json::from_slice(&std::fs::read(&self.path).ok()?).ok()?;
        (saved.key == self.key && saved.sum == sum(&saved.modules)).then_some(saved.modules)
    }

    pub fn save(&self, modules: &Modules) {
        let saved = Saved {
            key: self.key.clone(),
            sum: sum(modules),
            modules,
        };
        let Some(folder) = self.path.parent() else {
            return;
        };
        let _ = std::fs::create_dir_all(folder).and_then(|()| {
            let text = serde_json::to_vec(&saved)?;
            let file = tempfile::NamedTempFile::new_in(folder)?;
            std::fs::write(file.path(), text)?;
            file.persist(&self.path)?;
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests;
