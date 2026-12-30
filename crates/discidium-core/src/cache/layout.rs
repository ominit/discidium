use discidium_model::GuildFolder;

use super::*;

impl Cache {
    pub fn permissions(&self, channel: &Channel) -> Permissions {
        let (Some(guild), Some(me)) = (
            channel.guild_id.and_then(|guild| self.guilds.get(&guild)),
            self.me.as_ref(),
        ) else {
            return Permissions::ALL;
        };
        let Some(my_roles) = &guild.my_roles else {
            return Permissions::ALL;
        };
        let viewer = Viewer {
            guild: guild.id,
            owner: guild.owner_id,
            roles: &guild.roles,
            user: me.id,
            user_roles: my_roles,
        };
        self.after_time_out(
            guild.id,
            viewer.in_channel(&self.thread_parent(channel).permission_overwrites),
        )
    }

    pub fn can_send(&self, channel: &Channel) -> bool {
        let allowed = self.permissions(channel);
        if !channel.kind.is_thread() {
            return allowed.contains(Permissions::SEND_MESSAGES);
        }
        let locked = channel
            .thread_metadata
            .as_ref()
            .is_some_and(|metadata| metadata.locked);
        allowed.contains(Permissions::SEND_MESSAGES_IN_THREADS)
            && (!locked || allowed.contains(Permissions::MANAGE_THREADS))
    }

    pub fn can_start_thread(&self, channel: &Channel) -> bool {
        channel.guild_id.is_some()
            && matches!(channel.kind, ChannelKind::Text | ChannelKind::Announcement)
            && self
                .permissions(channel)
                .contains(Permissions::CREATE_PUBLIC_THREADS)
    }

    pub fn can_view(&self, channel: &Channel) -> bool {
        self.permissions(channel)
            .contains(Permissions::VIEW_CHANNEL)
    }

    pub fn find_channels<'a>(
        &'a self,
        guild: &'a GuildInfo,
        matches: impl Fn(&Channel) -> bool + 'a,
    ) -> impl Iterator<Item = &'a Channel> {
        guild
            .channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            .filter(move |channel| {
                channel.kind.has_text()
                    && !channel.kind.is_thread()
                    && channel.kind != ChannelKind::Category
                    && matches(channel)
                    && self.can_view(channel)
            })
    }

    pub fn channel_entries(&self, guild: GuildId) -> Vec<ChannelEntry<'_>> {
        self.channel_entries_with_selection(guild, None)
    }

    pub fn channel_entries_with_selection(
        &self,
        guild: GuildId,
        selected: Option<ChannelId>,
    ) -> Vec<ChannelEntry<'_>> {
        let Some(info) = self.guilds.get(&guild) else {
            return Vec::new();
        };
        let mut top = Vec::new();
        let mut categories = Vec::new();
        let mut children = BTreeMap::<ChannelId, Vec<&Channel>>::new();
        let mut threads = BTreeMap::<ChannelId, Vec<&Channel>>::new();
        let bot = self.me.as_ref().is_some_and(|me| me.bot);
        for channel in info.channels.iter().filter_map(|id| self.channels.get(id)) {
            if channel.kind.is_thread() {
                if let Some(parent) = channel.parent_id
                    && (selected == Some(channel.id)
                        || (!channel.is_archived() && (bot || self.is_joined(channel.id))))
                {
                    threads.entry(parent).or_default().push(channel);
                }
            } else if channel.kind == ChannelKind::Category {
                categories.push(channel);
            } else if let Some(parent) = channel.parent_id {
                let siblings = children.entry(parent).or_default();
                if self.can_view(channel) {
                    siblings.push(channel);
                }
            } else if self.can_view(channel) {
                top.push(channel);
            }
        }

        let mut entries = Vec::with_capacity(info.channels.len());
        append_channels(&mut entries, top, 0, &mut threads);
        categories.sort_by_key(|channel| (channel.position.unwrap_or_default(), channel.id));
        for category in categories {
            let group = match children.remove(&category.id) {
                Some(group) if group.is_empty() => continue,
                Some(group) => group,
                None if self.can_view(category) => Vec::new(),
                None => continue,
            };
            entries.push(ChannelEntry {
                channel: category,
                depth: 0,
            });
            append_channels(&mut entries, group, 1, &mut threads);
        }
        let orphans = children.into_values().flatten().collect();
        append_channels(&mut entries, orphans, 0, &mut threads);
        entries
    }

    pub fn private_channels(&self) -> Vec<&Channel> {
        let mut channels: Vec<&Channel> = self
            .channels
            .values()
            .filter(|channel| channel.kind.is_private())
            .collect();
        channels.sort_by(|a, b| {
            let a_key = a.last_message_id.map_or(a.id.get(), |id| id.get());
            let b_key = b.last_message_id.map_or(b.id.get(), |id| id.get());
            b_key.cmp(&a_key)
        });
        channels
    }
}

fn append_channels<'a>(
    entries: &mut Vec<ChannelEntry<'a>>,
    mut channels: Vec<&'a Channel>,
    depth: u8,
    threads: &mut BTreeMap<ChannelId, Vec<&'a Channel>>,
) {
    channels.sort_by_key(|channel| {
        let voice = matches!(channel.kind, ChannelKind::Voice | ChannelKind::Stage);
        (voice, channel.position.unwrap_or_default(), channel.id)
    });
    for channel in channels {
        entries.push(ChannelEntry { channel, depth });
        if let Some(mut replies) = threads.remove(&channel.id) {
            replies.sort_by_key(|thread| thread.id);
            entries.extend(replies.into_iter().map(|channel| ChannelEntry {
                channel,
                depth: depth + 1,
            }));
        }
    }
}

#[derive(Clone, Debug)]
pub enum RailEntry<'a> {
    Guild(&'a GuildInfo),
    Folder {
        folder: &'a GuildFolder,
        guilds: Vec<&'a GuildInfo>,
    },
}

impl Cache {
    pub fn rail(&self) -> Vec<RailEntry<'_>> {
        let Some(folders) = &self.settings.folders else {
            return self.guilds().map(RailEntry::Guild).collect();
        };
        let filed: BTreeSet<GuildId> = folders
            .iter()
            .flat_map(|folder| folder.guilds.iter().copied())
            .collect();
        let mut entries: Vec<RailEntry<'_>> = self
            .guild_order
            .iter()
            .rev()
            .filter(|id| !filed.contains(id))
            .filter_map(|id| self.guilds.get(id))
            .map(RailEntry::Guild)
            .collect();
        for folder in folders {
            let guilds: Vec<&GuildInfo> = folder
                .guilds
                .iter()
                .filter_map(|id| self.guilds.get(id))
                .collect();
            if folder.id.is_none() {
                entries.extend(guilds.into_iter().map(RailEntry::Guild));
            } else if !guilds.is_empty() {
                entries.push(RailEntry::Folder { folder, guilds });
            }
        }
        entries
    }
}
