use std::path::PathBuf;
use std::sync::mpsc::channel;

use discidium_core::net::Cookies;
use tracing::warn;

use crate::private_file;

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
            if let Err(error) = private_file::write(&path, &text) {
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

#[cfg(test)]
mod tests;
