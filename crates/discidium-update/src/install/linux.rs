use std::path::{Path, PathBuf};
use std::sync::Arc;

use rune_update::engine::UpdateEngine;
use rune_update::linux::{Linux, LinuxUpdateConfig};
use rune_update::platform::Platform;

use crate::updates::Log;

pub fn run_if_asked(data_dir: impl FnOnce() -> Option<PathBuf>) {
    if crate::asked("--apply-update") {
        rune_update::linux::run_if_asked(data_dir);
    }
}

pub fn platform(exe: &Path, engine: Arc<UpdateEngine>) -> Option<Arc<dyn Platform>> {
    let config = LinuxUpdateConfig::from_updater(engine.config());
    let platform = Linux::with_engine(exe, config, engine, Arc::new(Log))?;
    Some(Arc::new(platform))
}
