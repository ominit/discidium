use std::path::{Path, PathBuf};
use std::sync::Arc;

use rune_update::engine::UpdateEngine;
use rune_update::macos::{MacPlatform, MacUpdateConfig};
use rune_update::platform::Platform;

use crate::updates::Log;

pub fn run_if_asked(data_dir: impl FnOnce() -> Option<PathBuf>) {
    rune_update::macos::run_if_asked(data_dir);
}

pub fn platform(exe: &Path, engine: Arc<UpdateEngine>) -> Option<Arc<dyn Platform>> {
    let config = engine.config().clone();
    let platform = MacPlatform::with_engine(
        exe,
        config,
        MacUpdateConfig::default(),
        engine,
        Arc::new(Log),
    )?;
    Some(Arc::new(platform))
}
