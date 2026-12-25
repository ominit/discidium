use rune::FileDialogOptions;

use super::*;

impl State {
    pub(super) fn downloader(&self, url: &str) -> Option<Transport> {
        let outside = self
            .backend
            .replay
            .as_ref()
            .is_some_and(|replay| !url.starts_with(&replay.api_url()));
        self.transport.clone().filter(|_| !outside)
    }

    pub fn save_as(&mut self, url: String, name: String, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Save file".to_owned(),
            file_name: Some(name),
            ..FileDialogOptions::default()
        };
        tx.save_file(options, move |s: &mut Self, answer, _tx| match answer {
            Ok(Some(path)) => s.save_to(url, path),
            Ok(None) => {}
            Err(error) => s.notify_problem(format!("Couldn't open the save window: {error}")),
        });
    }

    fn save_to(&mut self, url: String, path: PathBuf) {
        let Some(transport) = self.downloader(&url) else {
            self.file_saved(Err("it can't be downloaded here".to_owned()));
            return;
        };
        let (inbox, wake) = (self.inbox_tx.clone(), Arc::clone(&self.backend.wake));
        self.backend.runtime.spawn(async move {
            let saved = async {
                let bytes = fetch(&transport, &url, None).await?;
                tokio::fs::write(&path, bytes)
                    .await
                    .map_err(|error| error.to_string())
            }
            .await;
            let _ = inbox.send(Inbox::Saved(saved));
            wake();
        });
    }

    pub(super) fn file_saved(&mut self, saved: Result<(), String>) {
        if let Err(error) = saved {
            self.notify_problem(format!("Couldn't save the file: {error}"));
        }
    }
}

pub(super) async fn fetch(
    transport: &Transport,
    url: &str,
    most: Option<u64>,
) -> Result<Vec<u8>, String> {
    let response = transport
        .data(url)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("Discord returned {}", response.status().as_u16()));
    }
    if let (Some(size), Some(most)) = (response.content_length(), most)
        && size > most
    {
        return Err("it's too big to play here".to_owned());
    }
    let bytes = response.bytes().await.map_err(|error| error.to_string())?;
    Ok(bytes.to_vec())
}
