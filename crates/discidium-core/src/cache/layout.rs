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
        let Some(info) = self.guilds.get(&guild) else {
            return Vec::new();
        };
        let all: Vec<&Channel> = info
            .channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            .filter(|channel| {
                !matches!(
                    channel.kind,
                    ChannelKind::PublicThread
                        | ChannelKind::PrivateThread
                        | ChannelKind::AnnouncementThread
                )
            })
            .collect();
        let channels: Vec<&Channel> = all
            .iter()
            .copied()
            .filter(|channel| {
                if channel.kind != ChannelKind::Category {
                    return self.can_view(channel);
                }
                let mut children = all
                    .iter()
                    .filter(|child| child.parent_id == Some(channel.id))
                    .peekable();
                if children.peek().is_none() {
                    return self.can_view(channel);
                }
                children.any(|child| self.can_view(child))
            })
            .collect();
        let sort_key = |channel: &&Channel| {
            let voice_like = matches!(channel.kind, ChannelKind::Voice | ChannelKind::Stage);
            (voice_like, channel.position.unwrap_or_default(), channel.id)
        };
        let mut top: Vec<&Channel> = channels
            .iter()
            .copied()
            .filter(|channel| channel.kind != ChannelKind::Category && channel.parent_id.is_none())
            .collect();
        top.sort_by_key(sort_key);
        let mut categories: Vec<&Channel> = channels
            .iter()
            .copied()
            .filter(|channel| channel.kind == ChannelKind::Category)
            .collect();
        categories.sort_by_key(|channel| (channel.position.unwrap_or_default(), channel.id));

        let mut entries: Vec<ChannelEntry<'_>> = top
            .into_iter()
            .map(|channel| ChannelEntry { channel, depth: 0 })
            .collect();
        for category in categories {
            entries.push(ChannelEntry {
                channel: category,
                depth: 0,
            });
            let mut children: Vec<&Channel> = channels
                .iter()
                .copied()
                .filter(|channel| {
                    channel.kind != ChannelKind::Category && channel.parent_id == Some(category.id)
                })
                .collect();
            children.sort_by_key(sort_key);
            entries.extend(
                children
                    .into_iter()
                    .map(|channel| ChannelEntry { channel, depth: 1 }),
            );
        }
        let placed: Vec<ChannelId> = entries.iter().map(|entry| entry.channel.id).collect();
        let mut orphans: Vec<&Channel> = channels
            .iter()
            .copied()
            .filter(|channel| !placed.contains(&channel.id))
            .collect();
        orphans.sort_by_key(sort_key);
        entries.extend(
            orphans
                .into_iter()
                .map(|channel| ChannelEntry { channel, depth: 0 }),
        );
        let mut with_threads = Vec::with_capacity(entries.len());
        for entry in entries {
            let threads = if entry.channel.kind == ChannelKind::Category {
                Vec::new()
            } else {
                self.threads_in(entry.channel)
            };
            with_threads.push(entry);
            with_threads.extend(threads.into_iter().map(|channel| ChannelEntry {
                channel,
                depth: entry.depth.saturating_add(1),
            }));
        }
        with_threads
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
