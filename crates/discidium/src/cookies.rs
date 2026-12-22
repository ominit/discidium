use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;

use directories::ProjectDirs;
use discidium_core::net::Cookies;
use tracing::warn;

pub fn system_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "discidium").map(|dirs| dirs.data_local_dir().join("cookies.json"))
}

pub fn open(path: Option<PathBuf>) -> Cookies {
    let Some(path) = path else {
        return Cookies::default();
    };
    let saved = std::fs::read_to_string(&path).unwrap_or_default();
    let (sender, receiver) = channel::<String>();
    std::thread::spawn(move || {
        while let Ok(mut text) = receiver.recv() {
            while let Ok(newer) = receiver.try_recv() {
                text = newer;
            }
            if let Err(error) = write(&path, &text) {
                warn!(%error, path = %path.display(), "could not save cookies");
            }
        }
    });
    Cookies::restore(&saved, move |text| {
        if sender.send(text).is_err() {
            warn!("the cookie writer stopped");
        }
    })
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let partial = path.with_extension("partial");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&partial)?.write_all(text.as_bytes())?;
    std::fs::rename(partial, path)
}

#[cfg(test)]
mod tests;
