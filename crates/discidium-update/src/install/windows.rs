use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use rune_update::apply::ApplyHostConfig;
use rune_update::engine::UpdateEngine;
use rune_update::platform::Platform;
use rune_update::store::UpdateStore;
use rune_update::win_install::{self, InstallLocation, ProductSpec};
use rune_update::windows::supervisor::SupervisorConfig;
use rune_update::windows::{WindowsOptions, WindowsPlatform, receipt};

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

pub fn next_version(_folder: &Path, store: &dyn UpdateStore, version: &str) -> Option<Command> {
    let ready = receipt::staged(store).filter(|ready| ready.version == version)?;
    let exe = std::env::current_exe().ok()?;
    let folder = ready.staged_path(exe.parent()?);
    Some(Command::new(folder.join(exe.file_name()?)))
}

pub struct Setup {
    exe: PathBuf,
    pub folder: PathBuf,
    pub installed: bool,
    pub has_shortcut: bool,
    pub desktop_shortcut: bool,
}

impl Setup {
    pub fn found() -> Option<Self> {
        if std::env::args_os().len() > 1 {
            return None;
        }
        let exe = std::env::current_exe().ok()?;
        win_install::read_overlay_from_path(&exe).ok()??;
        let product = product();
        let current = win_install::installed_root(&product)
            .filter(|folder| folder.join(&product.exe).is_file());
        let installed = current.is_some();
        Some(Self {
            exe,
            folder: current.or_else(|| win_install::default_root(&product))?,
            installed,
            has_shortcut: installed && on_desktop(&product),
            desktop_shortcut: !installed,
        })
    }

    pub fn install_under(&mut self, parent: &Path) -> Result<(), String> {
        let named = |folder: &Path| {
            folder
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(NAME))
        };
        let folder = if named(parent) {
            parent.to_owned()
        } else {
            parent.join(NAME)
        };
        let found = InstallLocation::resolve(&product(), Some(&folder))?;
        found.root().clone_into(&mut self.folder);
        Ok(())
    }

    pub fn installer(&self) -> impl FnOnce() -> Result<(), String> + Send + 'static {
        let mut command = Command::new(&self.exe);
        command.args(["--no-launch", "--root"]).arg(&self.folder);
        if self.desktop_shortcut {
            command.arg("--desktop-shortcut");
        }
        command.stdin(Stdio::null());
        let app = self.folder.join(product().exe);
        move || {
            let done = command.output().map_err(|error| error.to_string())?;
            if done.status.success() {
                let started = Command::new(&app)
                    .current_dir(win_install::folders::profile().unwrap_or_else(std::env::temp_dir))
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                return started
                    .map(drop)
                    .map_err(|error| format!("Discidium is installed but didn't start: {error}"));
            }
            let said = String::from_utf8_lossy(&done.stderr);
            let reason = said.trim().trim_start_matches("error: ");
            Err(if reason.is_empty() {
                format!("the installer stopped with {}", done.status)
            } else {
                reason.to_owned()
            })
        }
    }
}

fn on_desktop(product: &ProductSpec) -> bool {
    let link = product.shortcut_file_name().ok();
    let link = link.and_then(|name| Some(win_install::folders::desktop()?.join(name)));
    link.is_some_and(|link| link.is_file())
}
