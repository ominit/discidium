use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use rune_update::engine::UpdateEngine;
use rune_update::linux::env::apply_scrubbed_env;
use rune_update::linux::receipt::{StagedKind, read_staged_receipt};
use rune_update::linux::{Linux, LinuxUpdateConfig};
use rune_update::platform::Platform;
use rune_update::store::UpdateStore;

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

pub fn next_version(folder: &Path, _store: &dyn UpdateStore, version: &str) -> Option<Command> {
    let ready = read_staged_receipt(folder)
        .filter(|ready| ready.version == version && ready.kind == StagedKind::AppImage)?;
    let mut command = Command::new(ready.ready_dir(folder)?.join(&ready.payload));
    let mounted = std::env::var_os("APPDIR").map(PathBuf::from);
    apply_scrubbed_env(&mut command, mounted.as_deref(), None);
    if ready.needs_extract_and_run {
        command.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    }
    Some(command)
}

#[cfg(test)]
mod tests;
