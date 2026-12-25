use discidium_model::{ChannelId, ChannelKind, GuildId, Overwrite, RoleId, UserId};
use serde_json::{Map, Value, json};

use super::{Method, percent_encode};

pub const BANS_PAGE: usize = 1000;
const REASON_LIMIT: usize = 512;
const BLANK_TEMPLATE: &str = "2TffvPucqHkN";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewInvite {
    pub max_age: u32,
    pub max_uses: u32,
    pub temporary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberChange {
    Nickname(Option<String>),
    TimeOut(Option<String>),
    Mute(bool),
    Deafen(bool),
    Move(Option<ChannelId>),
}

impl MemberChange {
    fn body(&self) -> Value {
        match self {
            Self::Nickname(nick) => json!({ "nick": nick }),
            Self::TimeOut(until) => json!({ "communication_disabled_until": until }),
            Self::Mute(mute) => json!({ "mute": mute }),
            Self::Deafen(deaf) => json!({ "deaf": deaf }),
            Self::Move(channel) => json!({ "channel_id": channel }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewChannel {
    pub name: String,
    pub kind: ChannelKind,
    pub parent: Option<ChannelId>,
    pub overwrites: Vec<Overwrite>,
}

impl NewChannel {
    fn body(&self) -> Value {
        let mut body = json!({
            "type": self.kind,
            "name": self.name,
            "permission_overwrites": self.overwrites,
        });
        if let (Some(parent), Some(body)) = (self.parent, body.as_object_mut()) {
            body.insert("parent_id".to_owned(), json!(parent));
        }
        body
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelPlace {
    pub channel: ChannelId,
    pub position: i32,
    pub moved_to: Option<MovedTo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovedTo {
    pub parent: Option<ChannelId>,
    pub sync: bool,
}

impl ChannelPlace {
    fn body(&self) -> Value {
        let mut body = json!({ "id": self.channel, "position": self.position });
        if let (Some(moved), Some(body)) = (self.moved_to, body.as_object_mut()) {
            body.insert("parent_id".to_owned(), json!(moved.parent));
            body.insert("lock_permissions".to_owned(), json!(moved.sync));
        }
        body
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ServerRequest {
    Invites {
        guild: GuildId,
    },
    CreateInvite {
        channel: ChannelId,
        invite: NewInvite,
        location: &'static str,
    },
    RevokeInvite {
        guild: GuildId,
        code: String,
    },
    Kick {
        guild: GuildId,
        user: UserId,
    },
    Ban {
        guild: GuildId,
        user: UserId,
        delete_seconds: u32,
    },
    Unban {
        guild: GuildId,
        user: UserId,
    },
    Bans {
        guild: GuildId,
        after: Option<UserId>,
    },
    ChangeMember {
        guild: GuildId,
        user: UserId,
        change: MemberChange,
    },
    ChangeOwnNickname {
        guild: GuildId,
        nick: Option<String>,
    },
    SetRole {
        guild: GuildId,
        user: UserId,
        role: RoleId,
        given: bool,
    },
    CreateChannel {
        guild: GuildId,
        channel: NewChannel,
    },
    EditChannel {
        channel: ChannelId,
        changes: Map<String, Value>,
    },
    DeleteChannel {
        channel: ChannelId,
    },
    ArrangeChannels {
        guild: GuildId,
        places: Vec<ChannelPlace>,
    },
    SetOverwrite {
        channel: ChannelId,
        overwrite: Overwrite,
    },
    RemoveOverwrite {
        channel: ChannelId,
        target: u64,
    },
    CreateServer {
        name: String,
        icon: Option<String>,
    },
    EditServer {
        guild: GuildId,
        changes: Map<String, Value>,
    },
    DeleteServer {
        guild: GuildId,
    },
    CreateRole {
        guild: GuildId,
    },
    EditRole {
        guild: GuildId,
        role: RoleId,
        changes: Map<String, Value>,
    },
    ArrangeRoles {
        guild: GuildId,
        places: Vec<(RoleId, i32)>,
    },
    DeleteRole {
        guild: GuildId,
        role: RoleId,
    },
}

impl ServerRequest {
    pub const fn method(&self) -> Method {
        match self {
            Self::Invites { .. } | Self::Bans { .. } => Method::Get,
            Self::CreateInvite { .. }
            | Self::CreateChannel { .. }
            | Self::CreateServer { .. }
            | Self::CreateRole { .. } => Method::Post,
            Self::Ban { .. } | Self::SetRole { given: true, .. } | Self::SetOverwrite { .. } => {
                Method::Put
            }
            Self::ChangeMember { .. }
            | Self::ChangeOwnNickname { .. }
            | Self::EditChannel { .. }
            | Self::ArrangeChannels { .. }
            | Self::EditServer { .. }
            | Self::EditRole { .. }
            | Self::ArrangeRoles { .. } => Method::Patch,
            Self::RevokeInvite { .. }
            | Self::Kick { .. }
            | Self::Unban { .. }
            | Self::DeleteChannel { .. }
            | Self::RemoveOverwrite { .. }
            | Self::DeleteServer { .. }
            | Self::DeleteRole { .. }
            | Self::SetRole { given: false, .. } => Method::Delete,
        }
    }

    pub fn path(&self) -> String {
        match self {
            Self::Invites { guild } => format!("/guilds/{guild}/invites"),
            Self::CreateInvite { channel, .. } => format!("/channels/{channel}/invites"),
            Self::RevokeInvite { code, .. } => format!("/invites/{}", percent_encode(code)),
            Self::Kick { guild, user } | Self::ChangeMember { guild, user, .. } => {
                format!("/guilds/{guild}/members/{user}")
            }
            Self::ChangeOwnNickname { guild, .. } => format!("/guilds/{guild}/members/@me"),
            Self::Ban { guild, user, .. } | Self::Unban { guild, user } => {
                format!("/guilds/{guild}/bans/{user}")
            }
            Self::Bans { guild, after } => {
                let after = after.map(|user| format!("&after={user}"));
                format!(
                    "/guilds/{guild}/bans?limit={BANS_PAGE}{}",
                    after.unwrap_or_default()
                )
            }
            Self::SetRole {
                guild, user, role, ..
            } => format!("/guilds/{guild}/members/{user}/roles/{role}"),
            Self::CreateChannel { guild, .. } | Self::ArrangeChannels { guild, .. } => {
                format!("/guilds/{guild}/channels")
            }
            Self::EditChannel { channel, .. } | Self::DeleteChannel { channel } => {
                format!("/channels/{channel}")
            }
            Self::SetOverwrite { channel, overwrite } => {
                format!("/channels/{channel}/permissions/{}", overwrite.id)
            }
            Self::RemoveOverwrite { channel, target } => {
                format!("/channels/{channel}/permissions/{target}")
            }
            Self::CreateServer { .. } => "/guilds".to_owned(),
            Self::EditServer { guild, .. } | Self::DeleteServer { guild } => {
                format!("/guilds/{guild}")
            }
            Self::CreateRole { guild } | Self::ArrangeRoles { guild, .. } => {
                format!("/guilds/{guild}/roles")
            }
            Self::EditRole { guild, role, .. } | Self::DeleteRole { guild, role } => {
                format!("/guilds/{guild}/roles/{role}")
            }
        }
    }

    pub fn body(&self) -> Option<Value> {
        match self {
            Self::CreateInvite { invite, .. } => Some(json!({
                "max_age": invite.max_age,
                "max_uses": invite.max_uses,
                "target_type": null,
                "temporary": invite.temporary,
                "flags": 0,
            })),
            Self::Ban { delete_seconds, .. } => {
                Some(json!({ "delete_message_seconds": delete_seconds }))
            }
            Self::ChangeMember { change, .. } => Some(change.body()),
            Self::ChangeOwnNickname { nick, .. } => Some(json!({ "nick": nick })),
            Self::CreateChannel { channel, .. } => Some(channel.body()),
            Self::EditChannel { changes, .. }
            | Self::EditServer { changes, .. }
            | Self::EditRole { changes, .. } => Some(Value::Object(changes.clone())),
            Self::ArrangeChannels { places, .. } => {
                Some(places.iter().map(ChannelPlace::body).collect())
            }
            Self::SetOverwrite { overwrite, .. } => Some(json!(overwrite)),
            Self::CreateServer { name, icon } => Some(json!({
                "name": name,
                "icon": icon,
                "channels": [],
                "system_channel_id": null,
                "guild_template_code": BLANK_TEMPLATE,
            })),
            Self::CreateRole { .. } => {
                Some(json!({ "name": "new role", "color": 0, "permissions": "0" }))
            }
            Self::ArrangeRoles { places, .. } => Some(
                places
                    .iter()
                    .map(|(role, position)| json!({ "id": role, "position": position }))
                    .collect(),
            ),
            Self::Invites { .. }
            | Self::RevokeInvite { .. }
            | Self::Kick { .. }
            | Self::Unban { .. }
            | Self::Bans { .. }
            | Self::DeleteChannel { .. }
            | Self::RemoveOverwrite { .. }
            | Self::DeleteServer { .. }
            | Self::DeleteRole { .. }
            | Self::SetRole { .. } => None,
        }
    }

    pub fn context(&self) -> Option<Value> {
        if let Self::CreateInvite { location, .. } = self {
            Some(json!({ "location": location }))
        } else {
            None
        }
    }
}

pub fn encoded_reason(reason: &str) -> Option<String> {
    let reason: String = reason.trim().chars().take(REASON_LIMIT).collect();
    (!reason.is_empty()).then(|| percent_encode(&reason).replace(':', "%3A"))
}

#[cfg(test)]
mod tests;
