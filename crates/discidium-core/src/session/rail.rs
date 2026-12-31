use std::sync::Arc;

use discidium_http::Endpoint;
use discidium_model::UserSettings;

use super::{AccountKind, ClientEvent, Error, Session, Shared, StoredSettings};
use crate::{RailDrop, RailKey};

impl Session {
    pub fn move_rail_item(&self, source: RailKey, destination: RailDrop) -> bool {
        let save = self.kind() == AccountKind::User;
        let moved = self
            .shared
            .cache_mut()
            .move_rail_item(source, destination, save);
        if moved && save {
            let shared = Arc::clone(&self.shared);
            self.runtime.spawn(async move {
                let _turn = shared.rail_save.lock().await;
                let Some((revision, settings)) = shared.cache().next_rail_save() else {
                    return;
                };
                let result = save_folders(&shared, &settings).await;
                let version = result.as_ref().ok().copied().flatten();
                shared
                    .cache_mut()
                    .finish_rail_save(revision, result.is_ok(), version);
                if let Err(error) = result {
                    shared.publish(&ClientEvent::RequestFailed {
                        action: "save the server order".to_owned(),
                        error: error.to_string(),
                    });
                }
            });
        }
        moved
    }
}

async fn save_folders(shared: &Shared, settings: &UserSettings) -> Result<Option<u32>, Error> {
    let stored: StoredSettings = shared
        .request(Endpoint::UpdateSettingsProto {
            kind: 1,
            settings: settings.to_proto(),
            based_on: None,
        })
        .await?
        .json()?;
    if stored.out_of_date {
        return Err(Error::SettingsKeepChanging);
    }
    Ok(UserSettings::from_proto(&stored.settings).and_then(|s| s.data_version))
}

#[cfg(test)]
mod tests;
