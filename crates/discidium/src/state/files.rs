use std::path::{Path, PathBuf};
use std::sync::Arc;

use discidium_core::OutgoingFile;
use discidium_core::http::Upload;
use rune::{FileDialogOptions, Tx};
use tracing::warn;

use super::{Inbox, State};

const PREVIEW_LIMIT: u64 = 25 * 1024 * 1024;
const IMAGE_ENDINGS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
pub const PREVIEW_PT: f32 = 140.0;

pub struct StagedFile {
    pub id: u64,
    pub name: String,
    pub size: Option<u64>,
    pub preview: Option<String>,
    file: OutgoingFile,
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
            let Some(preview) =
                self.push_staged(name, size, OutgoingFile::Path(path.clone()), shown)
            else {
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
        let client = self.client_mut()?;
        client.files.push(StagedFile {
            id,
            name,
            size,
            preview: shown.then(|| key.clone()),
            file,
        });
        client.composer.focused = true;
        Some(key)
    }

    pub fn unstage(&mut self, id: u64) {
        if let Some(client) = self.client_mut() {
            client.files.retain(|file| file.id != id);
            client.composer.focused = true;
        }
    }
}

pub(super) fn outgoing(files: Vec<StagedFile>) -> Vec<OutgoingFile> {
    files.into_iter().map(|staged| staged.file).collect()
}
