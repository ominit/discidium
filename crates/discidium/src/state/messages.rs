use discidium_core::Outgoing;
use discidium_core::model::UsedIn;

use super::*;
use crate::shortcodes;

const THREAD_NAME_LIMIT: usize = 80;

fn thread_name(line: &str) -> String {
    let line = line.trim();
    let Some((end, _)) = line.char_indices().nth(THREAD_NAME_LIMIT) else {
        return line.to_owned();
    };
    let cut = line.get(..end).unwrap_or_default();
    let whole_words = cut.rfind(char::is_whitespace).and_then(|at| cut.get(..at));
    let name = whole_words.unwrap_or(cut);
    format!(
        "{}...",
        name.trim_end_matches(|c: char| !c.is_alphanumeric())
    )
}

impl State {
    pub(super) fn written(&self, field: &TextEdit, here: Option<GuildId>) -> String {
        let content = completion::expand_pills(field).trim().to_owned();
        let Some(client) = self.client() else {
            return content;
        };
        let cache = client.session.cache();
        let mut content =
            shortcodes::replace_all(&content, |name| shortcodes::find(&cache, here, name));
        drop(cache);
        self.plugins.compose(&mut content);
        content
    }

    pub fn send(&mut self) {
        if !self.can_submit() {
            return;
        }
        let Some(client) = self.client() else {
            return;
        };
        let here = client.guild_here(&client.session.cache());
        let content = self.written(&client.composer, here);
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(channel) = client.channel else {
            return;
        };
        let excess = client.characters_over(&content);
        if excess > 0 {
            client.notice = Some(format!("That message is {excess} characters too long."));
            return;
        }
        client.completion = None;
        let editing = matches!(client.draft, Draft::Edit { .. });
        if content.is_empty() && (editing || client.files.is_empty()) {
            return;
        }
        if !editing && client.must_wait(channel) {
            return;
        }
        client.composer.clear();
        client.last_draft.clear();
        if client
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|view| view.detached)
        {
            client.return_to_present(channel);
        }

        let reply_to = match std::mem::replace(&mut client.draft, Draft::Message) {
            Draft::Edit { id } => {
                client.session.edit_message(channel, id, content);
                client.refresh();
                return;
            }
            Draft::Reply { id, ping, .. } => Some(discidium_core::ReplyTo { message: id, ping }),
            Draft::Message => None,
        };
        client
            .session
            .note_emoji(crate::emoji::keys::in_text(&content), UsedIn::Message);
        client.unread_from = None;
        client.hold_ack = None;
        client.jump = Some(Jump::Newest);
        let files = super::files::outgoing(&std::mem::take(&mut client.files));
        client.uploading += usize::from(!files.is_empty());
        client.session.send(Outgoing {
            files,
            reply_to,
            ..Outgoing::new(channel, content)
        });
        client.refresh();
    }

    pub fn completion_key(&mut self, key: &rune::Key) -> bool {
        let Some(client) = self.client_mut() else {
            return false;
        };
        let Some(completion) = client.completion.as_mut() else {
            return false;
        };
        if *key == rune::Key::Up || *key == rune::Key::Down {
            completion.step(*key == rune::Key::Down);
        } else if *key == rune::Key::Tab || *key == rune::Key::Enter {
            client.accept_completion(None);
        } else if *key == rune::Key::Escape {
            client.completion_dismissed = Some(completion.start);
            client.completion = None;
        } else {
            return false;
        }
        true
    }

    pub fn composer_changed(&mut self) {
        let silent = self.settings.silent_typing;
        if let Some(client) = self.client_mut() {
            client.notice_draft(silent);
        }
        self.request_composer_images();
    }

    pub fn pick_completion(&mut self, index: usize) {
        if let Some(client) = self.client_mut() {
            client.accept_completion(Some(index));
        }
    }

    pub fn open_message_menu(&mut self, message: MessageId, spot: Spot) {
        if let Some(client) = self.client_mut() {
            client.session.load_emoji_uses();
            client.menu = Some(message);
            client.spot = spot;
        }
    }

    pub fn hover_message(&mut self, message: MessageId, inside: bool, tx: &mut Tx) {
        if let Some(client) = self.client_mut() {
            if inside {
                client.session.load_emoji_uses();
                client.hovered = Some(message);
            } else if client.hovered == Some(message) {
                client.hovered = None;
            }
        }
        self.show_tools(tx);
    }

    pub fn hold_shift(&mut self, held: bool, tx: &mut Tx) {
        self.shift = held;
        self.show_tools(tx);
    }

    fn show_tools(&mut self, tx: &mut Tx) {
        let shift = self.shift;
        let changed = self.client_mut().is_some_and(|client| {
            let wanted = shift && (client.every_tool || client.hovered.is_some());
            if !wanted {
                client.pointed_tool = None;
            }
            std::mem::replace(&mut client.every_tool, wanted) != wanted
        });
        if !changed {
            tx.live_only();
        }
    }

    pub fn point_at_tool(&mut self, message: MessageId, tool: &'static str, inside: bool) {
        if let Some(client) = self.client_mut() {
            let tool = (message, tool);
            if inside {
                client.pointed_tool = Some(tool);
            } else if client.pointed_tool == Some(tool) {
                client.pointed_tool = None;
            }
        }
    }

    pub fn delete_now(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut()
            && let Some(channel) = client.channel
        {
            client.session.delete_message(channel, message);
        }
    }

    pub fn close_message_menu(&mut self) {
        if let Some(client) = self.client_mut() {
            client.menu = None;
        }
    }

    pub fn reply_to(&mut self, message: MessageId) {
        let ping = self.settings.reply_pings;
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(author) = client.message(message).map(|item| item.author.clone()) else {
            return;
        };
        client.menu = None;
        client.draft = Draft::Reply {
            id: message,
            author,
            ping,
        };
        client.composer.focused = true;
    }

    pub fn toggle_reply_ping(&mut self) {
        if let Some(client) = self.client_mut()
            && let Draft::Reply { ping, .. } = &mut client.draft
        {
            *ping = !*ping;
        }
    }

    pub fn start_edit(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(raw) = client.message(message).map(|item| item.raw.clone()) else {
            return;
        };
        let cache = client.session.cache();
        let guild = client
            .channel
            .and_then(|channel| cache.channel(channel))
            .and_then(|channel| channel.guild_id);
        let composer = completion::with_pills(
            &raw,
            &crate::snapshot::CacheNames::new(&cache, guild).names(),
        );
        drop(cache);
        client.menu = None;
        client.draft = Draft::Edit { id: message };
        client.composer = composer;

        client.composer.focused = true;
        client.last_draft.clone_from(&client.composer.text);
    }

    pub fn delete(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.menu = None;
        client.confirm = Some(Confirm::Delete(message));
    }

    pub fn cancel_draft(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if matches!(client.draft, Draft::Edit { .. }) {
            client.composer.clear();
            client.last_draft.clear();
        }
        client.draft = Draft::Message;
    }

    pub fn react(&mut self, message: MessageId, choice: usize) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.menu = None;
        let Some(channel) = client.channel else {
            return;
        };
        let Some(emoji) = client
            .snapshot
            .channel
            .as_ref()
            .and_then(|view| view.reaction_choices.get(choice))
            .map(|choice| choice.emoji.clone())
        else {
            return;
        };
        client.react(channel, message, &emoji);
    }

    pub fn see_reactions(&mut self, message: MessageId, visible: bool) {
        if let Some(client) = self.client_mut() {
            if visible {
                client.seen_reactions.insert(message);
            } else {
                client.seen_reactions.remove(&message);
            }
        }
        if visible {
            self.show_plugins_reactions();
        }
    }

    pub fn see_thread(&mut self, thread: ChannelId, visible: bool) {
        let Some(client) = self
            .client_mut()
            .filter(|client| client.session.kind() == AccountKind::Bot)
        else {
            return;
        };
        if visible {
            client.seen_threads.insert(thread);
            if client.online() {
                client.session.load_latest_reply(thread);
            }
        } else {
            client.seen_threads.remove(&thread);
        }
    }

    pub fn toggle_reaction(&mut self, message: MessageId, index: usize) {
        let Some(client) = self.client() else {
            return;
        };
        let Some(channel) = client.channel else {
            return;
        };
        let Some(reaction) = client
            .message(message)
            .and_then(|item| item.reactions.get(index))
        else {
            return;
        };
        client.react(channel, message, &reaction.emoji);
    }

    pub fn edit_last(&mut self) -> bool {
        let Some(client) = self.client() else {
            return false;
        };
        if !client.composer.text.is_empty() || client.draft != Draft::Message {
            return false;
        }
        let Some(last) = client
            .snapshot
            .channel
            .as_ref()
            .and_then(|channel| {
                channel
                    .messages
                    .iter()
                    .rev()
                    .find(|message| message.editable())
            })
            .map(|message| message.id)
        else {
            return false;
        };
        self.start_edit(last);
        true
    }

    pub fn reveal_spoilers(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut() {
            client.revealed.insert(message);
        }
    }

    pub fn reload_pins(&mut self) {
        if let Some(client) = self.client()
            && client.online()
            && client.pins_open()
            && let Some(channel) = client.channel
        {
            client.session.load_pins(channel);
        }
    }

    pub fn retry(&mut self, message: MessageId) {
        if !self.can_submit() {
            return;
        }
        let Some(client) = self.client_mut() else {
            return;
        };
        if let Some(message) = client.session.resend(message) {
            client.uploading += usize::from(!message.files.is_empty());
            client.refresh();
        }
    }

    pub fn discard(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.session.discard_unsent(message);
        client.refresh();
    }

    pub fn open_dm(&mut self, user: discidium_core::model::UserId) {
        if let Some(client) = self.client_mut() {
            client.menu = None;
            client.context = None;
            if client.hide_profile() {
                client.refresh();
            }
            if client.online() {
                client.session.open_dm(user);
            } else {
                let known = client.session.cache().direct_channel(user);
                if let Some(channel) = known {
                    self.open_direct(channel);
                } else {
                    client.notice = Some("That conversation isn't available offline.".to_owned());
                }
            }
        }
    }

    pub fn paste(&mut self, content: &rune::ClipboardContent) -> bool {
        if let Some(image) = content.image() {
            self.stage_image(image.png().to_vec());
            return true;
        }
        if !content.files().is_empty() {
            self.stage(content.files().to_vec());
            return true;
        }
        false
    }

    pub(super) fn notify_problem(&mut self, problem: String) {
        if let Some(client) = self.client_mut() {
            client.notice = Some(problem);
        }
    }

    pub fn dismiss_notice(&mut self) {
        if let Some(client) = self.client_mut() {
            client.notice = None;
        }
    }

    pub fn start_thread(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(channel) = client.channel else {
            return;
        };
        let name = client
            .message(message)
            .and_then(|item| item.content.lines().find(|line| !line.trim().is_empty()))
            .map_or_else(|| "New thread".to_owned(), thread_name);
        client.menu = None;
        client.session.start_thread(channel, message, name);
    }

    pub fn join_thread(&mut self) {
        if let Some(client) = self.client()
            && let Some(channel) = client.channel
        {
            client.session.join_thread(channel);
        }
    }

    pub fn set_pinned(&mut self, message: MessageId, pinned: bool) {
        if let Some(client) = self.client_mut()
            && let Some(channel) = client.channel
        {
            client.menu = None;
            client.session.set_pinned(channel, message, pinned);
        }
    }

    pub fn press_button(&mut self, message: MessageId, custom_id: String) {
        if let Some(client) = self.client()
            && let Some(channel) = client.channel
        {
            client.session.press_button(channel, message, &custom_id);
        }
    }

    pub fn show_blocked(&mut self) {
        if let Some(client) = self.client_mut() {
            client.show_blocked = true;
            client.refresh();
        }
    }

    pub fn start_forward(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut() {
            client.menu = None;
            if let Some(channel) = client.channel {
                client.open_switcher(Errand::Forward(channel, message), "");
            }
        }
    }

    pub fn mark_unread(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(channel) = client.channel else {
            return;
        };
        client.menu = None;
        client.hold_ack = Some(channel);
        client.session.mark_unread(channel, message);
        client.unread_from = Some(MessageId::new(message.get().saturating_sub(1)));
        client.refresh();
    }

    pub fn jump_to_present(&mut self) {
        if let Some(client) = self.client_mut()
            && client.online()
            && let Some(channel) = client.channel
        {
            client.return_to_present(channel);
            client.refresh();
        }
    }

    pub fn jump_to(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut() {
            client.jump_to(message);
        }
    }

    pub fn load_older(&mut self) {
        if let Some(client) = self.client_mut()
            && client.online()
            && let Some(channel) = client.channel
        {
            client.history_error = None;
            client.session.load_history(channel);
        }
    }
}

#[cfg(test)]
mod tests;
