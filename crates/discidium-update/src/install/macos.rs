use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use rune_update::engine::UpdateEngine;
use rune_update::macos::bundle::find_app_bundle;
use rune_update::macos::receipt::read_staged_receipt;
use rune_update::macos::{MacPlatform, MacUpdateConfig};
use rune_update::platform::Platform;
use rune_update::store::UpdateStore;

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

pub fn next_version(folder: &Path, _store: &dyn UpdateStore, version: &str) -> Option<Command> {
    let ready = read_staged_receipt(folder).filter(|ready| ready.version == version)?;
    let app = find_app_bundle(&ready.ready_dir(folder)?.join("unpacked")).ok()?;
    let exe = std::env::current_exe().ok()?;
    Some(Command::new(
        app.join("Contents/MacOS").join(exe.file_name()?),
    ))
}
