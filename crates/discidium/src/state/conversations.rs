use std::collections::BTreeMap;

use discidium_core::model::UserId;

use super::*;

type Conversations = BTreeMap<UserId, Vec<ChannelId>>;

pub(super) struct Saved {
    file: Option<PathBuf>,
    known: Conversations,
}

impl Saved {
    pub fn load(file: Option<PathBuf>) -> Self {
        let known = file
            .as_ref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { file, known }
    }

    fn change(&mut self, change: impl FnOnce(&mut Conversations)) {
        let before = self.known.clone();
        change(&mut self.known);
        if self.known == before {
            return;
        }
        let Some(file) = &self.file else {
            return;
        };
        let written = serde_json::to_string(&self.known)
            .map_err(std::io::Error::other)
            .and_then(|text| crate::private_file::write(file, &text));
        if let Err(error) = written {
            warn!(%error, "could not save the bot's conversations");
        }
    }
}

impl State {
    pub(super) fn remember_conversations(&mut self, session: SessionId, event: &ClientEvent) {
        let Some(session) = self
            .client()
            .into_iter()
            .chain(self.other_accounts())
            .map(|client| &client.session)
            .find(|known| known.id() == session && known.kind() == AccountKind::Bot)
            .cloned()
        else {
            return;
        };
        let Some(bot) = session.cache().me().map(|me| me.id) else {
            return;
        };
        if matches!(event, ClientEvent::Connection(ConnectionState::Connected)) {
            let known = self.conversations.known.get(&bot).cloned();
            session.restore_conversations(known.unwrap_or_default());
            return;
        }
        let direct = matches!(event, ClientEvent::ChannelOpened { .. })
            || matches!(event, ClientEvent::Gateway(gateway)
                if matches!(gateway.as_ref(), Event::MessageCreate(message) if message.guild_id.is_none()));
        if direct {
            let open: Vec<ChannelId> = session
                .cache()
                .private_channels()
                .into_iter()
                .map(|channel| channel.id)
                .collect();
            self.conversations.change(|known| {
                let known = known.entry(bot).or_default();
                for channel in open {
                    if !known.contains(&channel) {
                        known.push(channel);
                    }
                }
            });
        }
    }

    pub(super) fn forget_conversation(&mut self, channel: ChannelId) {
        self.conversations.change(|known| {
            for channels in known.values_mut() {
                channels.retain(|known| *known != channel);
            }
        });
    }
}
