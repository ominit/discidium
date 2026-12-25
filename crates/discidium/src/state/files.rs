use std::path::{Path, PathBuf};
use std::sync::Arc;

use discidium_core::OutgoingFile;
use discidium_core::http::Upload;
use rune::{FileDialogOptions, Tx};
use tracing::warn;

use super::{Inbox, Screen, State};
use crate::snapshot::Lightbox;

const PREVIEW_LIMIT: u64 = 25 * 1024 * 1024;
const IMAGE_ENDINGS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
pub const PREVIEW_PT: f32 = 140.0;
const DOUBLE_ENDINGS: [&str; 3] = [".tar.gz", ".tar.xz", ".tar.zst"];
const SPOILER: &str = "SPOILER_";
const RANDOM_NAME: usize = 7;

pub struct StagedFile {
    pub id: u64,
    pub name: String,
    original: String,
    sized: bool,
    pub size: Option<u64>,
    pub spoiler: bool,
    pub preview: Option<String>,
    file: OutgoingFile,
}

impl StagedFile {
    pub fn is_hidden(&self) -> bool {
        self.name != self.original
    }

    fn to_send(&self) -> OutgoingFile {
        let mark = if self.spoiler { SPOILER } else { "" };
        let name = format!("{mark}{}", self.name);
        match &self.file {
            OutgoingFile::Path { path, .. } => OutgoingFile::Path {
                path: path.clone(),
                name,
            },
            OutgoingFile::Ready(upload) => OutgoingFile::Ready(Upload {
                name,
                bytes: upload.bytes.clone(),
            }),
        }
    }

    fn hide_name(&mut self) {
        self.name = random_name(&self.original);
    }
}

fn random_name(original: &str) -> String {
    let lower = original.to_ascii_lowercase();
    let start = DOUBLE_ENDINGS
        .iter()
        .find(|ending| lower.ends_with(*ending))
        .and_then(|ending| original.len().checked_sub(ending.len()))
        .or_else(|| original.rfind('.'))
        .unwrap_or(original.len());
    let random: String = std::iter::repeat_with(fastrand::alphanumeric)
        .take(RANDOM_NAME)
        .collect();
    format!("{random}{}", original.get(start..).unwrap_or_default())
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ending| ending.to_str())
        .is_some_and(|ending| {
            IMAGE_ENDINGS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(ending))
        })
}

impl State {
    pub fn choose_files(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Attach files".to_owned(),
            ..FileDialogOptions::default()
        };
        tx.open_files(options, |s: &mut Self, answer, _tx| match answer {
            Ok(Some(paths)) => s.stage(paths),
            Ok(None) => {}
            Err(error) => s.notify_problem(format!("Couldn't open the file picker: {error}")),
        });
    }

    fn can_attach(&self) -> bool {
        self.client()
            .and_then(|client| client.snapshot.channel.as_ref())
            .is_some_and(|channel| channel.can_send && channel.can_attach && !channel.joinable)
            && self.client().is_some_and(|client| {
                let forum = client
                    .snapshot
                    .channel
                    .as_ref()
                    .is_some_and(|channel| channel.forum.is_some());
                forum == client.manage.post().is_some()
            })
    }

    pub fn stage(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            let size = std::fs::metadata(&path).ok().map(|details| details.len());
            let name = path.file_name().map_or_else(
                || "file".to_owned(),
                |name| name.to_string_lossy().into_owned(),
            );
            let shown = is_image(&path) && size.is_some_and(|size| size <= PREVIEW_LIMIT);
            let Some(preview) = self.push_staged(
                name.clone(),
                size,
                OutgoingFile::Path {
                    path: path.clone(),
                    name,
                },
                shown,
            ) else {
                return;
            };
            if !shown {
                continue;
            }
            self.show_file(path, preview);
        }
    }

    pub(super) fn stage_image(&mut self, bytes: Vec<u8>) {
        let size = u64::try_from(bytes.len()).ok();
        let file = OutgoingFile::Ready(Upload {
            name: "image.png".to_owned(),
            bytes: bytes.clone(),
        });
        if let Some(preview) = self.push_staged("image.png".to_owned(), size, file, true) {
            self.images.loaded(preview, bytes);
        }
    }

    fn push_staged(
        &mut self,
        name: String,
        size: Option<u64>,
        file: OutgoingFile,
        shown: bool,
    ) -> Option<String> {
        if !self.can_attach() {
            self.notify_problem("You can't attach files here.".to_owned());
            return None;
        }
        self.staged_files += 1;
        let id = self.staged_files;
        let key = format!("staged:{id}");
        if shown {
            self.images.expect(&key, PREVIEW_PT);
        }
        let spoiler = name.starts_with(SPOILER);
        let name = name.trim_start_matches(SPOILER).to_owned();
        let mut staged = StagedFile {
            id,
            name: name.clone(),
            original: name,
            sized: false,
            size,
            spoiler,
            preview: shown.then(|| key.clone()),
            file,
        };
        if self.settings.hide_file_names {
            staged.hide_name();
        }
        let client = self.client_mut()?;
        if let Some(post) = client.manage.post_mut() {
            post.files.push(staged);
        } else {
            client.files.push(staged);
            client.composer.focused = true;
        }
        Some(key)
    }

    pub(super) fn previews_ready(&mut self) -> bool {
        let Screen::Client(client) = &mut self.screen else {
            return false;
        };
        let mut ready = false;
        for file in client.staged_mut().filter(|file| !file.sized) {
            file.sized = file
                .preview
                .as_deref()
                .and_then(|key| self.images.get(key))
                .is_some_and(|image| image.size().is_some());
            ready |= file.sized;
        }
        ready
    }

    pub fn toggle_file_name(&mut self, id: u64) {
        if let Some(client) = self.client_mut()
            && let Some(file) = client.staged_mut().find(|file| file.id == id)
        {
            if file.is_hidden() {
                file.name.clone_from(&file.original);
            } else {
                file.hide_name();
            }
        }
    }

    pub fn toggle_spoiler(&mut self, id: u64) {
        if let Some(client) = self.client_mut()
            && let Some(file) = client.staged_mut().find(|file| file.id == id)
        {
            file.spoiler = !file.spoiler;
        }
    }

    pub fn open_staged(&mut self, id: u64) {
        let Some(file) = self
            .client_mut()
            .and_then(|client| client.staged_mut().find(|file| file.id == id))
        else {
            return;
        };
        let Some(key) = file.preview.clone() else {
            return;
        };
        let (name, source) = (file.name.clone(), file.file.clone());
        let full = format!("{key}:full");
        let picture = Lightbox::of_file(full.clone(), name);
        if !self.images.is_expected(&full) {
            self.images.expect(&full, picture.image.longest());
            match source {
                OutgoingFile::Path { path, .. } => self.show_file(path, full),
                OutgoingFile::Ready(upload) => self.images.loaded(full, upload.bytes),
            }
        }
        self.open_picture(picture);
    }

    fn show_file(&self, path: PathBuf, key: String) {
        let (inbox, wake) = (self.inbox_tx.clone(), Arc::clone(&self.backend.wake));
        self.backend.runtime.spawn(async move {
            match tokio::fs::read(&path).await {
                Ok(bytes) => {
                    let _ = inbox.send(Inbox::Avatar { url: key, bytes });
                    wake();
                }
                Err(error) => warn!(%error, "could not preview the file"),
            }
        });
    }

    pub fn unstage(&mut self, id: u64) {
        if let Some(client) = self.client_mut() {
            if let Some(post) = client.manage.post_mut() {
                post.files.retain(|file| file.id != id);
                return;
            }
            client.files.retain(|file| file.id != id);
            client.composer.focused = true;
        }
    }
}

pub(super) fn outgoing(files: &[StagedFile]) -> Vec<OutgoingFile> {
    files.iter().map(StagedFile::to_send).collect()
}

#[cfg(test)]
mod tests;
