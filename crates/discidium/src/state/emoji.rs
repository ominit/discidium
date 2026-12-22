use discidium_core::model::MessageId;
use rune::TextEdit;

use super::{Screen, State};
use crate::emoji::Purpose;

impl State {
    pub fn toggle_emoji(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.emoji.take().is_none() {
            client.open_emoji(Purpose::Compose);
        }
    }

    pub fn react_with_any(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut() {
            client.react_picker = None;
            client.menu = None;
            client.open_emoji(Purpose::React(message));
        }
    }

    pub fn emoji_field(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => match &mut client.emoji {
                Some(panel) => &mut panel.query,
                None => &mut self.scratch,
            },
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn pick_emoji(&mut self, tag: Option<String>) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(panel) = client.emoji.take() else {
            return;
        };
        let picked = match &tag {
            Some(tag) => panel.choice(tag),
            None => panel.first(),
        };
        let Some(choice) = picked.cloned() else {
            client.emoji = Some(panel);
            return;
        };
        match panel.purpose {
            Purpose::React(message) => {
                if let Some(channel) = client.channel {
                    let mine = client.message(message).is_some_and(|item| {
                        item.reactions
                            .iter()
                            .any(|reaction| reaction.me && reaction.emoji.same(&choice.emoji))
                    });
                    client
                        .session
                        .toggle_reaction(channel, message, &choice.emoji, mine);
                }
            }
            Purpose::Compose => {
                if choice.image.is_some() {
                    let range = client.composer.range();
                    client.composer.replace_with_pill(
                        range.0..range.1,
                        choice.tag,
                        &format!(":{}:", choice.name),
                    );
                } else {
                    client.composer.insert(&choice.tag);
                }
                client.composer.focused = true;
            }
        }
    }
}
