use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{GuildId, Id, Role, RoleId, UserId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Permissions(pub u64);

impl Permissions {
    pub const CREATE_INVITE: Self = Self(1 << 0);
    pub const KICK_MEMBERS: Self = Self(1 << 1);
    pub const BAN_MEMBERS: Self = Self(1 << 2);
    pub const ADMINISTRATOR: Self = Self(1 << 3);
    pub const MANAGE_CHANNELS: Self = Self(1 << 4);
    pub const MANAGE_GUILD: Self = Self(1 << 5);
    pub const STREAM: Self = Self(1 << 9);
    pub const VIEW_CHANNEL: Self = Self(1 << 10);
    pub const ATTACH_FILES: Self = Self(1 << 15);
    pub const SEND_MESSAGES: Self = Self(1 << 11);
    pub const MANAGE_MESSAGES: Self = Self(1 << 13);
    pub const READ_MESSAGE_HISTORY: Self = Self(1 << 16);
    pub const MANAGE_THREADS: Self = Self(1 << 34);
    pub const CREATE_PUBLIC_THREADS: Self = Self(1 << 35);
    pub const SEND_MESSAGES_IN_THREADS: Self = Self(1 << 38);
    pub const PIN_MESSAGES: Self = Self(1 << 51);
    pub const CONNECT: Self = Self(1 << 20);
    pub const SPEAK: Self = Self(1 << 21);
    pub const MUTE_MEMBERS: Self = Self(1 << 22);
    pub const DEAFEN_MEMBERS: Self = Self(1 << 23);
    pub const MOVE_MEMBERS: Self = Self(1 << 24);
    pub const CHANGE_NICKNAME: Self = Self(1 << 26);
    pub const MANAGE_NICKNAMES: Self = Self(1 << 27);
    pub const MANAGE_ROLES: Self = Self(1 << 28);
    pub const MODERATE_MEMBERS: Self = Self(1 << 40);
    pub const SEND_VOICE_MESSAGES: Self = Self(1 << 46);
    pub const SEND_POLLS: Self = Self(1 << 49);
    pub const BYPASS_SLOWMODE: Self = Self(1 << 52);
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(u64::MAX);

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl Serialize for Permissions {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Permissions {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct BitsVisitor;

        impl Visitor<'_> for BitsVisitor {
            type Value = u64;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a permission bitfield as a string or integer")
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<u64, E> {
                Ok(v)
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<u64, E> {
                u64::try_from(v)
                    .map_err(|_negative| E::invalid_value(de::Unexpected::Signed(v), &self))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<u64, E> {
                v.parse()
                    .map_err(|_not_a_number| E::invalid_value(de::Unexpected::Str(v), &self))
            }
        }

        deserializer.deserialize_any(BitsVisitor).map(Self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overwrite {
    pub id: Id<Overwrite>,
    #[serde(rename = "type")]
    pub kind: u8,
    #[serde(default)]
    pub allow: Permissions,
    #[serde(default)]
    pub deny: Permissions,
}

pub struct Viewer<'a> {
    pub guild: GuildId,
    pub owner: Option<UserId>,
    pub roles: &'a [Role],
    pub user: UserId,
    pub user_roles: &'a [RoleId],
}

impl Viewer<'_> {
    pub fn base(&self) -> Permissions {
        if self.owner == Some(self.user) {
            return Permissions::ALL;
        }
        let everyone = self.guild.cast::<Role>();
        let bits = self
            .roles
            .iter()
            .filter(|role| role.id == everyone || self.user_roles.contains(&role.id))
            .fold(0, |bits, role| bits | role.permissions.0);
        if bits & Permissions::ADMINISTRATOR.0 != 0 {
            return Permissions::ALL;
        }
        Permissions(bits)
    }

    pub fn in_channel(&self, overwrites: &[Overwrite]) -> Permissions {
        let base = self.base();
        if base == Permissions::ALL {
            return base;
        }
        let mut bits = base.0;
        let everyone = self.guild.get();
        if let Some(overwrite) = overwrites
            .iter()
            .find(|overwrite| overwrite.id.get() == everyone)
        {
            bits = (bits & !overwrite.deny.0) | overwrite.allow.0;
        }
        let (allow, deny) = overwrites
            .iter()
            .filter(|overwrite| {
                overwrite.kind == 0
                    && overwrite.id.get() != everyone
                    && self
                        .user_roles
                        .iter()
                        .any(|role| role.get() == overwrite.id.get())
            })
            .fold((0, 0), |(allow, deny), overwrite| {
                (allow | overwrite.allow.0, deny | overwrite.deny.0)
            });
        bits = (bits & !deny) | allow;
        if let Some(overwrite) = overwrites
            .iter()
            .find(|overwrite| overwrite.kind == 1 && overwrite.id.get() == self.user.get())
        {
            bits = (bits & !overwrite.deny.0) | overwrite.allow.0;
        }
        Permissions(bits)
    }
}

#[cfg(test)]
mod tests;
