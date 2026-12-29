use serde::Deserialize;

use crate::{ClientStatus, GuildId, RoleId, Status, TimeOut, User};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ListGroup {
    pub id: String,
    #[serde(default)]
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ListPresence {
    pub status: Status,
    #[serde(default)]
    pub client_status: ClientStatus,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub activities: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ListMember {
    pub user: User,
    #[serde(default)]
    pub roles: Vec<RoleId>,
    #[serde(default)]
    pub nick: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::present")]
    pub communication_disabled_until: Option<TimeOut>,
    #[serde(default)]
    pub presence: Option<ListPresence>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub enum ListItem {
    #[serde(rename = "group")]
    Group(ListGroup),
    #[serde(rename = "member")]
    Member(Box<ListMember>),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "op")]
pub enum ListOp {
    #[serde(rename = "SYNC")]
    Sync {
        range: [usize; 2],
        #[serde(default, deserialize_with = "crate::lenient::vec")]
        items: Vec<ListItem>,
    },
    #[serde(rename = "INSERT")]
    Insert { index: usize, item: ListItem },
    #[serde(rename = "UPDATE")]
    Update { index: usize, item: ListItem },
    #[serde(rename = "DELETE")]
    Delete { index: usize },
    #[serde(rename = "INVALIDATE")]
    Invalidate { range: [usize; 2] },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MemberListUpdate {
    pub guild_id: GuildId,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub online_count: Option<u32>,
    #[serde(default)]
    pub member_count: Option<u32>,
    #[serde(default)]
    pub groups: Option<Vec<ListGroup>>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub ops: Vec<ListOp>,
}
