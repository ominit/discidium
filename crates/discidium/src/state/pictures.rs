use discidium_core::Picture;
use rune::FileDialogOptions;

use super::*;

const LARGEST: u64 = 10 * 1024 * 1024;
const ENDINGS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureFor {
    Avatar,
    Banner,
    Group(ChannelId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub picture: Picture,
    pub preview: String,
}

async fn read(path: PathBuf) -> Result<Picture, String> {
    let details = tokio::fs::metadata(&path)
        .await
        .map_err(|error| error.to_string())?;
    if details.len() > LARGEST {
        return Err("pictures can be at most 10 MB".to_owned());
    }
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|error| error.to_string())?;
    Picture::new(bytes).ok_or_else(|| "it isn't a PNG, JPEG, GIF or WebP picture".to_owned())
}

impl State {
    pub fn choose_picture(&mut self, wanted: PictureFor, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Choose a picture".to_owned(),
            filters: vec![("Pictures".to_owned(), ENDINGS.map(str::to_owned).to_vec())],
            ..FileDialogOptions::default()
        };
        tx.open_file(options, move |s: &mut Self, answer, _tx| match answer {
            Ok(Some(path)) => s.read_picture(wanted, path),
            Ok(None) => {}
            Err(error) => s.notify_problem(format!("Couldn't open the file picker: {error}")),
        });
    }

    pub(super) fn read_picture(&mut self, wanted: PictureFor, path: PathBuf) {
        let (inbox, wake) = (self.inbox_tx.clone(), Arc::clone(&self.backend.wake));
        self.backend.runtime.spawn(async move {
            let picture = read(path).await;
            let _ = inbox.send(Inbox::Picture { wanted, picture });
            wake();
        });
    }

    pub(super) fn picture_ready(&mut self, wanted: PictureFor, picture: Result<Picture, String>) {
        let picture = match picture {
            Ok(picture) => picture,
            Err(error) => {
                self.notify_problem(format!("Couldn't use that picture: {error}"));
                return;
            }
        };
        self.staged_files += 1;
        let preview = format!("picture:{}", self.staged_files);
        self.images.expect(&preview, 300.0);
        self.images
            .loaded(preview.clone(), picture.bytes().to_vec());
        let chosen = Chosen { picture, preview };
        match wanted {
            PictureFor::Avatar | PictureFor::Banner => {
                self.set_profile_picture(wanted == PictureFor::Avatar, Some(Some(chosen)));
            }
            PictureFor::Group(channel) => self.set_group_picture(channel, chosen.picture),
        }
    }
}
