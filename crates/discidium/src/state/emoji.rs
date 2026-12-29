use std::ops::Range;

use discidium_core::model::{
    ChannelId, FavoriteGif, MessageId, ReactionEmoji, StickerItem, UsedIn,
};
use discidium_core::{AccountKind, GifQuery, Outgoing, ReplyTo};
use rune::{Key, KeyEvent, TextEdit, Tx};

use super::{ClientScreen, Draft, Screen, Spot, State};
use crate::emoji::grid::{At, Step};
use crate::emoji::{Choice, Habits, Panel, Purpose, Tab, keys};

pub const GRID: &str = "picker-grid";

impl State {
    fn panel_mut(&mut self) -> Option<&mut Panel> {
        self.client_mut()?.emoji.as_mut()
    }

    fn change_habits(&mut self, change: impl FnOnce(&mut Habits)) {
        self.change_settings(|settings| change(&mut settings.picker));
        let habits = self.settings.picker.clone();
        if let Some(panel) = self.panel_mut() {
            panel.habits = habits;
        }
    }

    pub fn toggle_picker(&mut self) {
        let habits = self.settings.picker.clone();
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.emoji.take().is_some() {
            return;
        }
        let (purpose, tab) = match client.draft {
            Draft::Edit { .. } => (Purpose::Edit, Tab::Emoji),
            Draft::Message | Draft::Reply { .. } => (Purpose::Compose, habits.tab),
        };
        client.open_emoji(purpose, habits);
        client.show_tab(tab);
    }

    pub fn show_picker_tab(&mut self, tab: Tab) {
        self.change_habits(|habits| habits.tab = tab);
        if let Some(client) = self.client_mut() {
            client.show_tab(tab);
        }
    }

    pub fn toggle_tones(&mut self) {
        if let Some(panel) = self.panel_mut() {
            panel.choosing_tone = !panel.choosing_tone;
        }
    }

    pub fn choose_tone(&mut self, tone: u8) {
        self.change_habits(|habits| habits.tone = tone);
        if let Some(panel) = self.panel_mut() {
            panel.choosing_tone = false;
            panel.query.focused = true;
        }
        self.refresh_picker();
    }

    fn refresh_picker(&mut self) {
        if let Some(client) = self.client_mut()
            && let Some(panel) = &mut client.emoji
        {
            panel.forget();
            panel.refresh(&client.session.cache());
        }
    }

    pub fn picker_typed(&mut self, tx: &mut Tx) {
        if let Some(client) = self.client_mut()
            && let Some(panel) = &mut client.emoji
            && panel.refresh(&client.session.cache())
        {
            tx.scroll_to_instant(GRID, 0.0, 0.0);
        }
    }

    pub fn fold_section(&mut self, id: &str) {
        if let Some(panel) = self.panel_mut() {
            panel.fold(id);
            let folded = panel.habits.folded.clone();
            self.change_habits(|habits| habits.folded = folded);
        }
    }

    pub fn jump_to_section(&mut self, id: &str, tx: &mut Tx) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(panel) = &mut client.emoji else {
            return;
        };
        if !panel.query.text.is_empty() {
            panel.clear_query();
            panel.refresh(&client.session.cache());
        }
        let offset = match panel.tab {
            Tab::Emoji => panel.emoji.offset_of(id),
            Tab::Stickers => panel.stickers.offset_of(id),
            Tab::Gifs => None,
        };
        if let Some(offset) = offset {
            tx.scroll_to_instant(GRID, 0.0, offset);
        }
    }

    pub fn picker_scrolled(&mut self, rows: &Range<usize>) -> bool {
        let Some(panel) = self.panel_mut() else {
            return false;
        };
        match panel.tab {
            Tab::Emoji => panel.emoji.scrolled(rows),
            Tab::Stickers => panel.stickers.scrolled(rows),
            Tab::Gifs => false,
        }
    }

    pub fn point_at(&mut self, at: At) {
        let Some(panel) = self.panel_mut() else {
            return;
        };
        match panel.tab {
            Tab::Emoji => panel.emoji.select(at),
            Tab::Stickers => panel.stickers.select(at),
            Tab::Gifs => {}
        }
    }

    pub fn picker_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.mods.alt || event.mods.ctrl || event.mods.shift {
            return false;
        }
        let Some(panel) = self.panel_mut() else {
            return false;
        };
        let typed = !panel.query.text.is_empty();
        let step = if event.key == Key::Up {
            Step::Up
        } else if event.key == Key::Down {
            Step::Down
        } else if event.key == Key::Left && !typed {
            Step::Left
        } else if event.key == Key::Right && !typed {
            Step::Right
        } else {
            return false;
        };
        let row = match panel.tab {
            Tab::Emoji => panel.emoji.step(step),
            Tab::Stickers => panel.stickers.step(step),
            Tab::Gifs => return false,
        };
        if let Some(row) = row {
            tx.scroll_into_view_in(GRID, row);
        }
        true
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
        if let Some(panel) = self.panel_mut() {
            panel.clear_query();
            panel.gifs.back();
        }
    }

    pub fn browse_favorite_gifs(&mut self) {
        if let Some(client) = self.client_mut()
            && let Some(panel) = &mut client.emoji
        {
            panel.clear_query();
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
        if !self.can_submit() {
            return;
        }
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

    pub fn pick_sticker(&mut self, sticker: Option<StickerItem>) {
        if !self.can_submit() {
            return;
        }
        let Some(client) = self.client_mut() else {
            return;
        };
        let picked = sticker.or_else(|| {
            let stickers = &client.emoji.as_ref()?.stickers;
            stickers.item(stickers.selected()?).cloned()
        });
        let (Some(sticker), Some(channel)) = (picked, client.channel) else {
            return;
        };
        let reply_to = client.take_reply();
        client.session.send(Outgoing {
            stickers: vec![sticker],
            reply_to,
            ..Outgoing::new(channel, String::new())
        });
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
            let purpose = client.emoji.take().map(|panel| panel.purpose);
            match (&mut client.profile, purpose) {
                (Some(open), Some(Purpose::Profile)) => open.message.focused = true,
                _ => client.composer.focused = client.poll.is_none(),
            }
        }
    }

    pub fn react_with_any(&mut self, message: MessageId) {
        let habits = self.settings.picker.clone();
        if let Some(client) = self.client_mut() {
            client.menu = None;
            client.open_emoji(Purpose::React(message), habits);
            client.session.load_emoji_uses();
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
        let stay = self.shift;
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(panel) = client.emoji.take() else {
            return;
        };
        let picked = match &tag {
            Some(tag) => panel.choice(tag),
            None => panel.chosen(),
        };
        let Some(choice) = picked.filter(|choice| !choice.locked).cloned() else {
            client.emoji = Some(panel);
            return;
        };
        match panel.purpose {
            Purpose::React(message) => {
                if let Some(channel) = client.channel {
                    client.react(channel, message, &choice.emoji);
                }
            }
            Purpose::Answer(id) => self.set_poll_emoji(id, choice),
            Purpose::Compose | Purpose::Edit => {
                insert(&mut client.composer, choice);
                client.composer.focused = !stay;
                if stay {
                    client.emoji = Some(panel);
                }
            }
            Purpose::Profile => {
                if let Some(open) = &mut client.profile {
                    insert(&mut open.message, choice);
                    open.message.focused = !stay;
                    if stay {
                        client.emoji = Some(panel);
                    }
                }
            }
        }
    }
}

fn insert(field: &mut TextEdit, choice: Choice) {
    if choice.image.is_some() {
        let range = field.range();
        field.replace_with_pill(range.0..range.1, choice.tag, &format!(":{}:", choice.name));
    } else {
        field.insert(&choice.tag);
    }
}

impl ClientScreen {
    pub(super) fn react(&self, channel: ChannelId, message: MessageId, emoji: &ReactionEmoji) {
        let mine = self.message(message).is_some_and(|item| {
            item.reactions
                .iter()
                .any(|reaction| reaction.me && reaction.emoji.same(emoji))
        });
        self.session.toggle_reaction(channel, message, emoji, mine);
        if !mine {
            self.session
                .note_emoji(keys::of(emoji).into_iter().collect(), UsedIn::Reaction);
        }
    }

    fn show_tab(&mut self, tab: Tab) {
        let Some(panel) = &mut self.emoji else {
            return;
        };
        panel.switch(tab);
        match tab {
            Tab::Emoji => self.session.load_emoji_uses(),
            Tab::Stickers => self.session.load_sticker_packs(),
            Tab::Gifs => {
                let query = panel.gifs.open();
                self.session.load_gifs(query);
                if self.session.kind() == AccountKind::User {
                    self.session.load_favorite_gifs();
                }
            }
        }
        panel.refresh(&self.session.cache());
        self.show_favorite_gifs();
    }

    pub(super) fn show_favorite_gifs(&mut self) {
        if let Some(panel) = &mut self.emoji
            && let Some(gifs) = self.session.cache().favorite_gifs()
        {
            panel.gifs.set_favorites(gifs.newest_first());
        }
    }

    pub(super) fn take_reply(&mut self) -> Option<ReplyTo> {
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
