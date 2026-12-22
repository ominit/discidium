use std::path::{Path, PathBuf};
use std::sync::Arc;

use discidium_core::OutgoingFile;
use discidium_core::http::Upload;
use rune::{FileDialogOptions, Tx};
use tracing::warn;

use super::{Inbox, Screen, State};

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
    pub preview: Option<String>,
    file: OutgoingFile,
}

impl StagedFile {
    pub fn is_hidden(&self) -> bool {
        self.name != self.original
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
    let spoiler = original.strip_prefix(SPOILER).map_or("", |_| SPOILER);
    let random: String = std::iter::repeat_with(fastrand::alphanumeric)
        .take(RANDOM_NAME)
        .collect();
    format!(
        "{spoiler}{random}{}",
        original.get(start..).unwrap_or_default()
    )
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
            let inbox = self.inbox_tx.clone();
            let wake = Arc::clone(&self.backend.wake);
            self.backend.runtime.spawn(async move {
                match tokio::fs::read(&path).await {
                    Ok(bytes) => {
                        if inbox
                            .send(Inbox::Avatar {
                                url: preview,
                                bytes,
                            })
                            .is_ok()
                        {
                            wake();
                        }
                    }
                    Err(error) => warn!(%error, "could not preview the file"),
                }
            });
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
        let mut staged = StagedFile {
            id,
            name: name.clone(),
            original: name,
            sized: false,
            size,
            preview: shown.then(|| key.clone()),
            file,
        };
        if self.settings.hide_file_names {
            staged.hide_name();
        }
        let client = self.client_mut()?;
        client.files.push(staged);
        client.composer.focused = true;
        Some(key)
    }

    pub(super) fn previews_ready(&mut self) -> bool {
        let Screen::Client(client) = &mut self.screen else {
            return false;
        };
        let mut ready = false;
        for file in client.files.iter_mut().filter(|file| !file.sized) {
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
            && let Some(file) = client.files.iter_mut().find(|file| file.id == id)
        {
            if file.is_hidden() {
                file.name.clone_from(&file.original);
            } else {
                file.hide_name();
            }
        }
    }

    pub fn unstage(&mut self, id: u64) {
        if let Some(client) = self.client_mut() {
            client.files.retain(|file| file.id != id);
            client.composer.focused = true;
        }
    }
}

pub(super) fn outgoing(files: Vec<StagedFile>) -> Vec<OutgoingFile> {
    files
        .into_iter()
        .map(|staged| match staged.file {
            OutgoingFile::Path { path, .. } => OutgoingFile::Path {
                path,
                name: staged.name,
            },
            OutgoingFile::Ready(upload) => OutgoingFile::Ready(Upload {
                name: staged.name,
                ..upload
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests;
