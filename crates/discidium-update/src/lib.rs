#[cfg(feature = "self-update")]
mod install;
#[cfg(feature = "self-update")]
mod news;
#[cfg(not(feature = "self-update"))]
mod off;
#[cfg(feature = "self-update")]
mod signature;
#[cfg(feature = "self-update")]
mod updates;

use std::path::PathBuf;
use std::sync::Arc;

#[cfg(all(windows, feature = "self-update"))]
pub use self::install::Setup;
#[cfg(not(feature = "self-update"))]
pub use self::off::Updates;
#[cfg(feature = "self-update")]
pub use self::updates::Updates;

pub const APP_ID: &str = "io.github.ominit.discidium";
pub const NAME: &str = "Discidium";
pub const VERSION: &str = match RELEASE {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};
const SLUG: &str = "discidium";
const RELEASE: Option<&str> = option_env!("DISCIDIUM_VERSION");
const CHANNEL: &str = "stable";

pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub published_ms: Option<u64>,
    pub changes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Current,
    Ready {
        version: String,
        news: Vec<Release>,
    },
    Elsewhere {
        version: String,
        news: Vec<Release>,
    },
    Restarting,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Quit,
    Relaunch,
}

pub fn run_if_asked(data_dir: impl FnOnce() -> Option<PathBuf>) {
    if asked("--version") {
        println!("{SLUG} {VERSION} ({CHANNEL})");
        std::process::exit(0);
    }
    #[cfg(feature = "self-update")]
    install::run_if_asked(data_dir);
    #[cfg(not(feature = "self-update"))]
    drop(data_dir);
}

fn asked(flag: &str) -> bool {
    std::env::args_os().nth(1).is_some_and(|arg| arg == flag)
}
