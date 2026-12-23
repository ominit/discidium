use discidium_core::model::{FavoriteGif, MessageId};
use discidium_core::{AccountKind, GifQuery, ReplyTo};
use rune::TextEdit;

use super::{ClientScreen, Draft, Screen, Spot, State};
use crate::emoji::{Purpose, Tab};

impl State {
    pub fn toggle_picker(&mut self, tab: Tab) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.emoji.take_if(|panel| panel.tab == tab).is_some() {
            return;
        }
        if client.emoji.is_none() {
            client.open_emoji(Purpose::Compose, tab);
        }
        client.show_tab(tab);
    }

    pub fn show_picker_tab(&mut self, tab: Tab) {
        if let Some(client) = self.client_mut() {
            client.show_tab(tab);
        }
    }

    pub fn browse_gifs(&mut self, query: GifQuery) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(panel) = &mut client.emoji else {
            return;
        };
        if let GifQuery::Search(text) = &query {
            panel.query = TextEdit::new(text.clone());
            panel.query.focused = true;
        }
        let query = panel.gifs.ask(query);
        client.session.load_gifs(query);
    }

    pub fn leave_gifs(&mut self) {
        if let Some(panel) = self.client_mut().and_then(|client| client.emoji.as_mut()) {
            panel.query.clear();
            panel.gifs.back();
        }
    }

    pub fn browse_favorite_gifs(&mut self) {
        if let Some(client) = self.client_mut()
            && let Some(panel) = &mut client.emoji
        {
            panel.query.clear();
            panel.gifs.show_favorites();
            client.session.load_favorite_gifs();
        }
    }

    pub fn toggle_favorite(&mut self, gif: FavoriteGif) {
        let Some(client) = self.client() else {
            return;
        };
        let wanted = !client
            .session
            .cache()
            .favorite_gifs()
            .is_some_and(|gifs| gifs.contains(&gif.url));
        client.session.set_gif_favorite(gif, wanted);
    }

    pub fn pick_gif(&mut self, index: usize) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let picked = client.emoji.as_ref().and_then(|panel| {
            Some((
                panel.gifs.gif(index)?.clone(),
                panel.gifs.query().to_owned(),
            ))
        });
        let (Some((gif, query)), Some(channel)) = (picked, client.channel) else {
            return;
        };
        if let Some(id) = gif.id {
            client.session.note_gif_picked(id, query);
        }
        let reply_to = client.take_reply();
        client.session.send_message(channel, gif.url, reply_to);
        self.close_emoji();
        self.refresh_client();
    }

    pub fn pick_sticker(&mut self, index: usize) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let picked = client
            .emoji
            .as_ref()
            .and_then(|panel| panel.stickers.get(index).cloned());
        let (Some(sticker), Some(channel)) = (picked, client.channel) else {
            return;
        };
        let reply_to = client.take_reply();
        client.session.send_sticker(channel, sticker, reply_to);
        self.close_emoji();
        self.refresh_client();
    }

    fn refresh_client(&mut self) {
        if let Some(client) = self.client_mut() {
            client.refresh();
        }
    }

    pub fn react_at(&mut self, message: MessageId, spot: Spot) {
        self.react_with_any(message);
        if let Some(client) = self.client_mut() {
            client.spot = spot;
        }
    }

    pub fn close_emoji(&mut self) {
        if let Some(client) = self.client_mut() {
            client.emoji = None;
            client.composer.focused = true;
        }
    }

    pub fn react_with_any(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut() {
            client.menu = None;
            client.open_emoji(Purpose::React(message), Tab::Emoji);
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
        let Some(choice) = picked.filter(|choice| !choice.locked).cloned() else {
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

impl ClientScreen {
    fn show_tab(&mut self, tab: Tab) {
        let Some(panel) = &mut self.emoji else {
            return;
        };
        panel.switch(tab);
        panel.refresh(&self.session.cache());
        if tab == Tab::Gifs {
            let query = panel.gifs.open();
            self.session.load_gifs(query);
            if self.session.kind() == AccountKind::User {
                self.session.load_favorite_gifs();
            }
            self.show_favorite_gifs();
        }
    }

    pub(super) fn show_favorite_gifs(&mut self) {
        if let Some(panel) = &mut self.emoji
            && let Some(gifs) = self.session.cache().favorite_gifs()
        {
            panel.gifs.set_favorites(gifs.newest_first());
        }
    }

    fn take_reply(&mut self) -> Option<ReplyTo> {
        match std::mem::replace(&mut self.draft, Draft::Message) {
            Draft::Reply { id, ping, .. } => Some(ReplyTo { message: id, ping }),
            Draft::Message => None,
            edit @ Draft::Edit { .. } => {
                self.draft = edit;
                None
            }
        }
    }
}
