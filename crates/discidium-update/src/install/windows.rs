use std::path::{Path, PathBuf};
use std::sync::Arc;

use rune_update::apply::ApplyHostConfig;
use rune_update::engine::UpdateEngine;
use rune_update::platform::Platform;
use rune_update::win_install::{self, ProductSpec};
use rune_update::windows::supervisor::SupervisorConfig;
use rune_update::windows::{WindowsOptions, WindowsPlatform};

use super::OWNER;
use crate::updates::Log;
use crate::{APP_ID, CHANNEL, NAME, VERSION};

const REPOSITORY: &str = "https://github.com/ominit/discidium";

fn product() -> ProductSpec {
    ProductSpec::new(NAME, APP_ID, "discidium.exe", VERSION)
        .with_channels(CHANNEL, CHANNEL)
        .with_publisher(OWNER)
        .with_homepage(REPOSITORY)
        .with_scheme("")
}

pub fn run_if_asked(data_dir: impl FnOnce() -> Option<PathBuf>) {
    let data_dir = std::cell::OnceCell::from(data_dir());
    let folder = || data_dir.get().cloned().flatten();
    win_install::cli::run_if_asked_with_product(|| Some(product()), folder);
    rune_update::apply::run_if_asked_with(ApplyHostConfig::new(folder).with_windows(|| {
        SupervisorConfig {
            product: Some(product()),
            ..SupervisorConfig::default()
        }
    }));
}

pub fn platform(exe: &Path, engine: Arc<UpdateEngine>) -> Option<Arc<dyn Platform>> {
    let platform = WindowsPlatform::with_engine(
        exe,
        engine,
        Some(Arc::new(Log)),
        WindowsOptions {
            product: Some(product()),
            external_installer_url: Some(format!("{REPOSITORY}/releases/latest")),
            ..WindowsOptions::default()
        },
    )?;
    Some(platform)
}
