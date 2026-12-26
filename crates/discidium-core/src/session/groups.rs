use std::sync::Arc;

use discidium_http::Endpoint;
use discidium_model::{ChannelId, UserId};
use serde_json::{Value, json};

use super::{ClientEvent, Picture, Session};

impl Session {
    pub fn rename_group(&self, group: ChannelId, name: &str) {
        self.edit_group(group, json!({ "name": name }), "rename the group");
    }

    pub fn set_group_picture(&self, group: ChannelId, picture: Option<&Picture>) {
        let icon = picture.map_or(Value::Null, Picture::data);
        self.edit_group(group, json!({ "icon": icon }), "change the group's picture");
    }

    pub fn hand_over_group(&self, group: ChannelId, owner: UserId) {
        self.edit_group(group, json!({ "owner": owner }), "hand over the group");
    }

    pub fn add_to_group(&self, group: ChannelId, users: Vec<UserId>) {
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            for user in users {
                let added = shared.request(Endpoint::AddToGroup { group, user }).await;
                if let Err(error) = added {
                    shared.publish(&ClientEvent::RequestFailed {
                        action: "add them to the group".to_owned(),
                        error: error.to_string(),
                    });
                    return;
                }
            }
        });
    }

    pub fn remove_from_group(&self, group: ChannelId, user: UserId) {
        self.background_request(
            Endpoint::RemoveFromGroup { group, user },
            "remove them from the group",
        );
    }

    fn edit_group(&self, group: ChannelId, changes: Value, action: &'static str) {
        self.background_request(Endpoint::EditGroup { group, changes }, action);
    }
}

#[cfg(test)]
mod tests;
