use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::{Shared, now_iso, percent_decode};

type Key = (String, String);

#[derive(Default)]
pub struct Servers {
    invites: Vec<Value>,
    bans: BTreeMap<Key, Value>,
    members: BTreeMap<Key, Value>,
    voice: BTreeMap<Key, Value>,
    channels: BTreeMap<String, Value>,
    roles: BTreeMap<String, Value>,
}

pub struct Asked<'a> {
    pub method: &'a str,
    pub segments: &'a [&'a str],
    pub body: Option<&'a Value>,
    pub reason: Option<String>,
}

impl Asked<'_> {
    fn field(&self, name: &str) -> Value {
        self.body
            .and_then(|body| body.get(name))
            .cloned()
            .unwrap_or_default()
    }

    fn changes(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.body.and_then(Value::as_object).into_iter().flatten()
    }
}

fn key(guild: &str, user: &str) -> Key {
    (guild.to_owned(), user.to_owned())
}

fn set(target: &mut Value, name: &str, value: Value) {
    if let Some(target) = target.as_object_mut() {
        target.insert(name.to_owned(), value);
    }
}

fn is(value: &Value, name: &str, wanted: &str) -> bool {
    value.get(name).and_then(Value::as_str) == Some(wanted)
}

impl Shared {
    fn dispatched<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Value> {
        self.dispatches
            .iter()
            .filter(move |dispatch| is(dispatch, "t", name))
            .filter_map(|dispatch| dispatch.get("d"))
    }

    fn member(&self, guild: &str, user: &str) -> Value {
        if let Some(known) = Self::lock(&self.servers).members.get(&key(guild, user)) {
            return known.clone();
        }
        let listed = self
            .dispatched("GUILD_MEMBER_LIST_UPDATE")
            .filter(|list| is(list, "guild_id", guild))
            .filter_map(|list| list.pointer("/ops/0/items")?.as_array())
            .flatten()
            .filter_map(|item| item.get("member"))
            .find(|member| {
                member
                    .get("user")
                    .is_some_and(|listed| is(listed, "id", user))
            });
        let mut member = listed.cloned().unwrap_or_else(|| {
            let me = self.me();
            let person = if is(&me, "id", user) {
                me
            } else {
                self.user(user)
            };
            json!({ "user": person, "roles": [] })
        });
        set(&mut member, "guild_id", json!(guild));
        member
    }

    fn save_member(&self, guild: &str, user: &str, member: Value) {
        Self::lock(&self.servers)
            .members
            .insert(key(guild, user), member.clone());
        self.broadcast("GUILD_MEMBER_UPDATE", member);
    }

    fn change_member(&self, guild: &str, user: &str, asked: &Asked<'_>) -> Value {
        let mut member = self.member(guild, user);
        let mut heard = Map::new();
        for (name, value) in asked.changes() {
            match name.as_str() {
                "mute" | "deaf" | "channel_id" => {
                    heard.insert(name.clone(), value.clone());
                }
                _ => set(&mut member, name, value.clone()),
            }
        }
        if !heard.is_empty() {
            self.change_their_voice(guild, user, heard);
        }
        self.save_member(guild, user, member.clone());
        member
    }

    fn change_their_voice(&self, guild: &str, user: &str, changes: Map<String, Value>) {
        let recorded = self
            .dispatched("READY")
            .filter_map(|ready| ready.get("guilds")?.as_array())
            .flatten()
            .filter(|known| is(known, "id", guild))
            .filter_map(|known| known.get("voice_states")?.as_array())
            .flatten()
            .find(|state| is(state, "user_id", user))
            .cloned();
        let mut state = Self::lock(&self.servers)
            .voice
            .get(&key(guild, user))
            .cloned()
            .or(recorded)
            .unwrap_or_else(|| json!({ "user_id": user }));
        set(&mut state, "guild_id", json!(guild));
        for (name, value) in changes {
            set(&mut state, &name, value);
        }
        Self::lock(&self.servers)
            .voice
            .insert(key(guild, user), state.clone());
        self.broadcast("VOICE_STATE_UPDATE", state);
    }

    fn role(&self, id: &str) -> Option<Value> {
        if let Some(known) = Self::lock(&self.servers).roles.get(id) {
            return Some(known.clone());
        }
        self.dispatched("READY")
            .filter_map(|ready| ready.get("guilds")?.as_array())
            .flatten()
            .filter_map(|guild| guild.get("roles")?.as_array())
            .flatten()
            .find(|role| is(role, "id", id))
            .cloned()
    }

    fn save_role(&self, event: &str, guild: &str, role: &Value) {
        if let Some(id) = role.get("id").and_then(Value::as_str) {
            Self::lock(&self.servers)
                .roles
                .insert(id.to_owned(), role.clone());
        }
        self.broadcast(event, json!({ "guild_id": guild, "role": role }));
    }

    fn change_role(&self, guild: &str, id: &str, changes: &Value) -> Option<Value> {
        let mut role = self.role(id)?;
        for (name, value) in changes.as_object()? {
            set(&mut role, name, value.clone());
        }
        self.save_role("GUILD_ROLE_UPDATE", guild, &role);
        Some(role)
    }

    fn channel(&self, id: &str) -> Option<Value> {
        if let Some(known) = Self::lock(&self.servers).channels.get(id) {
            return Some(known.clone());
        }
        self.dispatched("READY")
            .filter_map(|ready| ready.get("guilds")?.as_array())
            .flatten()
            .find_map(|guild| {
                let channels = guild.get("channels")?.as_array()?;
                let mut channel = channels
                    .iter()
                    .find(|channel| is(channel, "id", id))?
                    .clone();
                set(&mut channel, "guild_id", guild.get("id")?.clone());
                Some(channel)
            })
    }

    fn save_channel(&self, event: &str, id: &str, channel: &Value) {
        Self::lock(&self.servers)
            .channels
            .insert(id.to_owned(), channel.clone());
        self.broadcast(event, channel.clone());
    }

    fn change_channel(&self, id: &str, changes: &Value) -> Option<Value> {
        let mut channel = self.channel(id)?;
        for (name, value) in changes.as_object()? {
            if name != "lock_permissions" {
                set(&mut channel, name, value.clone());
            }
        }
        self.save_channel("CHANNEL_UPDATE", id, &channel);
        Some(channel)
    }

    fn change_overwrite(&self, id: &str, target: &str, wanted: Option<Value>) -> Option<()> {
        let mut channel = self.channel(id)?;
        let mut overwrites = channel
            .get("permission_overwrites")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        overwrites.retain(|overwrite| !is(overwrite, "id", target));
        overwrites.extend(wanted);
        set(
            &mut channel,
            "permission_overwrites",
            Value::Array(overwrites),
        );
        self.save_channel("CHANNEL_UPDATE", id, &channel);
        Some(())
    }

    fn remove_member(&self, guild: &str, user: &str) {
        let person = self.member(guild, user).get("user").cloned();
        self.broadcast(
            "GUILD_MEMBER_REMOVE",
            json!({ "guild_id": guild, "user": person }),
        );
    }
}

pub fn answer(shared: &Shared, asked: &Asked<'_>) -> Option<(u16, Value)> {
    match (asked.method, asked.segments) {
        ("GET", ["guilds", guild, "invites"]) => {
            let invites: Vec<Value> = Shared::lock(&shared.servers)
                .invites
                .iter()
                .filter(|invite| invite.pointer("/guild/id") == Some(&json!(guild)))
                .cloned()
                .collect();
            Some((200, Value::Array(invites)))
        }
        ("POST", ["channels", channel, "invites"]) => {
            let code = format!("demo{}", shared.next_snowflake() % 100_000);
            let invite = json!({
                "code": code,
                "type": 0,
                "guild": { "id": shared.guild_of(channel) },
                "channel": { "id": channel, "type": 0 },
                "inviter": shared.me(),
                "uses": 0,
                "max_uses": asked.field("max_uses"),
                "max_age": asked.field("max_age"),
                "temporary": asked.field("temporary"),
                "created_at": now_iso(),
                "expires_at": null,
            });
            Shared::lock(&shared.servers).invites.push(invite.clone());
            Some((200, invite))
        }
        ("DELETE", ["invites", code]) => {
            let code = percent_decode(code);
            let mut servers = Shared::lock(&shared.servers);
            let index = servers
                .invites
                .iter()
                .position(|invite| is(invite, "code", &code))?;
            Some((200, servers.invites.remove(index)))
        }
        ("GET", ["guilds", guild, "bans"]) => {
            let bans: Vec<Value> = Shared::lock(&shared.servers)
                .bans
                .iter()
                .filter(|((known, _), _)| known == guild)
                .map(|(_, ban)| ban.clone())
                .collect();
            Some((200, Value::Array(bans)))
        }
        ("PUT", ["guilds", guild, "bans", user]) => {
            let person = shared.member(guild, user).get("user").cloned();
            Shared::lock(&shared.servers).bans.insert(
                key(guild, user),
                json!({ "user": person, "reason": asked.reason }),
            );
            shared.broadcast(
                "GUILD_BAN_ADD",
                json!({ "guild_id": guild, "user": person }),
            );
            shared.remove_member(guild, user);
            Some((204, Value::Null))
        }
        ("DELETE", ["guilds", guild, "bans", user]) => {
            let ban = Shared::lock(&shared.servers)
                .bans
                .remove(&key(guild, user))?;
            shared.broadcast(
                "GUILD_BAN_REMOVE",
                json!({ "guild_id": guild, "user": ban.get("user") }),
            );
            Some((204, Value::Null))
        }
        ("DELETE", ["guilds", guild, "members", user]) => {
            shared.remove_member(guild, user);
            Some((204, Value::Null))
        }
        ("PATCH", ["guilds", guild, "members", user]) => {
            let me = shared.me();
            let user = match *user {
                "@me" => me.get("id").and_then(Value::as_str)?,
                user => user,
            };
            Some((200, shared.change_member(guild, user, asked)))
        }
        (verb @ ("PUT" | "DELETE"), ["guilds", guild, "members", user, "roles", role]) => {
            let mut member = shared.member(guild, user);
            let mut roles: Vec<Value> = member
                .get("roles")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            roles.retain(|held| held.as_str() != Some(role));
            if verb == "PUT" {
                roles.push(json!(role));
            }
            set(&mut member, "roles", Value::Array(roles));
            shared.save_member(guild, user, member);
            Some((204, Value::Null))
        }
        ("POST", ["channels", forum, "threads"]) => {
            let id = shared.next_snowflake().to_string();
            let mut message = asked.field("message");
            set(&mut message, "id", json!(id));
            set(&mut message, "channel_id", json!(id));
            set(&mut message, "author", shared.me());
            set(&mut message, "timestamp", json!(now_iso()));
            shared.remember(&message);
            let post = json!({
                "id": id,
                "type": 11,
                "parent_id": forum,
                "guild_id": shared.guild_of(forum),
                "name": asked.field("name"),
                "applied_tags": asked.field("applied_tags"),
                "owner_id": shared.me().get("id"),
                "message_count": 0,
                "last_message_id": id,
                "thread_metadata": { "archived": false, "locked": false },
            });
            shared.broadcast("THREAD_CREATE", post.clone());
            shared.broadcast("MESSAGE_CREATE", message);
            Some((201, post))
        }
        ("POST", ["guilds"]) => {
            let id = shared.next_snowflake().to_string();
            let guild = json!({
                "id": id,
                "name": asked.field("name"),
                "icon": null,
                "owner_id": shared.me().get("id"),
                "roles": [{ "id": id, "name": "@everyone", "permissions": "68608" }],
                "channels": [{
                    "id": shared.next_snowflake().to_string(),
                    "type": 0,
                    "name": "general",
                    "position": 0,
                }],
            });
            shared.broadcast("GUILD_CREATE", guild.clone());
            Some((201, guild))
        }
        ("PATCH", ["guilds", guild]) => {
            let known = shared
                .dispatched("READY")
                .filter_map(|ready| ready.get("guilds")?.as_array())
                .flatten()
                .find(|known| is(known, "id", guild))?;
            let mut updated = json!({
                "id": guild,
                "name": known.pointer("/properties/name"),
                "icon": known.pointer("/properties/icon"),
                "owner_id": known.get("owner_id"),
            });
            if let Some(name) = asked.body?.get("name") {
                set(&mut updated, "name", name.clone());
            }
            shared.broadcast("GUILD_UPDATE", updated.clone());
            Some((200, updated))
        }
        ("DELETE", ["guilds", guild]) => {
            shared.broadcast("GUILD_DELETE", json!({ "id": guild }));
            Some((204, Value::Null))
        }
        ("POST", ["guilds", guild, "roles"]) => {
            let mut role = asked.body?.clone();
            set(&mut role, "id", json!(shared.next_snowflake().to_string()));
            set(&mut role, "position", json!(1));
            shared.save_role("GUILD_ROLE_CREATE", guild, &role);
            Some((200, role))
        }
        ("PATCH", ["guilds", guild, "roles"]) => {
            let places = asked.body?.as_array()?;
            let roles: Option<Vec<Value>> = places
                .iter()
                .map(|place| shared.change_role(guild, place.get("id")?.as_str()?, place))
                .collect();
            Some((200, Value::Array(roles?)))
        }
        ("PATCH", ["guilds", guild, "roles", role]) => {
            Some((200, shared.change_role(guild, role, asked.body?)?))
        }
        ("DELETE", ["guilds", guild, "roles", role]) => {
            shared.broadcast(
                "GUILD_ROLE_DELETE",
                json!({ "guild_id": guild, "role_id": role }),
            );
            Some((204, Value::Null))
        }
        ("POST", ["guilds", guild, "channels"]) => {
            let id = shared.next_snowflake().to_string();
            let mut channel = asked.body?.clone();
            set(&mut channel, "id", json!(id));
            set(&mut channel, "guild_id", json!(guild));
            shared.save_channel("CHANNEL_CREATE", &id, &channel);
            Some((201, channel))
        }
        ("PATCH", ["guilds", _, "channels"]) => {
            for place in asked.body?.as_array()? {
                shared.change_channel(place.get("id")?.as_str()?, place)?;
            }
            Some((204, Value::Null))
        }
        ("PATCH", ["channels", id]) => Some((200, shared.change_channel(id, asked.body?)?)),
        ("DELETE", ["channels", id]) => {
            let channel = shared.channel(id)?;
            shared.broadcast("CHANNEL_DELETE", channel.clone());
            Some((200, channel))
        }
        ("PUT", ["channels", id, "permissions", target]) => {
            shared.change_overwrite(id, target, asked.body.cloned())?;
            Some((204, Value::Null))
        }
        ("DELETE", ["channels", id, "permissions", target]) => {
            shared.change_overwrite(id, target, None)?;
            Some((204, Value::Null))
        }
        _ => None,
    }
}
