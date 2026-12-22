use super::*;

const THREAD_NAME_LIMIT: usize = 80;

#[derive(Default)]
struct UploadDraft {
    content: String,
    reply_to: Option<discidium_core::ReplyTo>,
}

impl State {
    pub fn send(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(channel) = client.channel else {
            return;
        };
        let content = completion::expand_pills(&client.composer).trim().to_owned();
        let excess = content
            .chars()
            .count()
            .saturating_sub(client.message_limit());
        if excess > 0 {
            client.notice = Some(format!("That message is {excess} characters too long."));
            return;
        }
        client.completion = None;
        client.composer.clear();
        client.last_draft.clear();
        if content.is_empty() {
            return;
        }
        if client
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|view| view.detached)
        {
            client.session.jump_to_present(channel);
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
        if client
            .session
            .send_message(channel, content, reply_to)
            .is_none()
        {
            warn!("tried to send before the session was ready");
        }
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
        if let Some(client) = self.client_mut() {
            client.notice_draft();
        }
        self.request_images();
    }

    pub fn pick_completion(&mut self, index: usize) {
        if let Some(client) = self.client_mut() {
            client.accept_completion(Some(index));
        }
    }

    pub fn toggle_message_menu(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut() {
            client.menu = (client.menu != Some(message)).then_some(message);
            client.confirm_delete = None;
        }
    }

    pub fn reply_to(&mut self, message: MessageId) {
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
            ping: true,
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
        let Some(channel) = client.channel else {
            return;
        };
        if client.confirm_delete == Some(message) {
            client.menu = None;
            client.confirm_delete = None;
            client.session.delete_message(channel, message);
        } else {
            client.confirm_delete = Some(message);
        }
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

    pub fn open_react_picker(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut() {
            client.react_picker = (client.react_picker != Some(message)).then_some(message);
        }
    }

    pub fn react(&mut self, message: MessageId, choice: usize) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.react_picker = None;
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
        let mine = client.message(message).is_some_and(|item| {
            item.reactions
                .iter()
                .any(|reaction| reaction.me && reaction.emoji.same(&emoji))
        });
        client
            .session
            .toggle_reaction(channel, message, &emoji, mine);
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
        client
            .session
            .toggle_reaction(channel, message, &reaction.emoji, reaction.me);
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

    pub fn retry(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let (Some(channel), Some(content)) = (
            client.channel,
            client.message(message).map(|item| item.raw.clone()),
        ) else {
            return;
        };
        client.session.discard_failed(channel, message);
        if client
            .session
            .send_message(channel, content, None)
            .is_none()
        {
            warn!("tried to resend before the session was ready");
        }
        client.refresh();
    }

    pub fn discard(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if let Some(channel) = client.channel {
            client.session.discard_failed(channel, message);
            client.refresh();
        }
    }

    pub fn open_dm(&mut self, user: discidium_core::model::UserId) {
        if let Some(client) = self.client_mut() {
            client.menu = None;
            client.session.open_dm(user);
        }
    }

    pub fn upload(&mut self, paths: Vec<std::path::PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if let Some((client, channel, draft)) = self.take_upload_draft() {
            client
                .session
                .send_files(channel, draft.content, paths, draft.reply_to);
        }
    }

    pub fn paste(&mut self, content: &rune::ClipboardContent) -> bool {
        if let Some(image) = content.image() {
            let bytes = image.png().to_vec();
            if let Some((client, channel, draft)) = self.take_upload_draft() {
                client.session.send_uploads(
                    channel,
                    draft.content,
                    vec![discidium_core::http::Upload {
                        name: "image.png".to_owned(),
                        bytes,
                    }],
                    draft.reply_to,
                );
            }
            return true;
        }
        if !content.files().is_empty() {
            self.upload(content.files().to_vec());
            return true;
        }
        false
    }

    fn take_upload_draft(&mut self) -> Option<(&mut ClientScreen, ChannelId, UploadDraft)> {
        let client = self.client_mut()?;
        let channel = client.channel?;
        if !client
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|view| view.can_send)
        {
            return None;
        }
        if matches!(client.draft, Draft::Edit { .. }) {
            return Some((client, channel, UploadDraft::default()));
        }
        if client.too_long() {
            return None;
        }
        let reply_to = match std::mem::replace(&mut client.draft, Draft::Message) {
            Draft::Reply { id, ping, .. } => Some(discidium_core::ReplyTo { message: id, ping }),
            Draft::Message | Draft::Edit { .. } => None,
        };
        let content = completion::expand_pills(&client.composer).trim().to_owned();
        client.completion = None;
        client.composer.clear();
        client.last_draft.clear();
        Some((client, channel, UploadDraft { content, reply_to }))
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
        let name: String = client
            .message(message)
            .map(|item| item.content.lines().next().unwrap_or_default().to_owned())
            .filter(|line| !line.trim().is_empty())
            .unwrap_or_else(|| "New thread".to_owned())
            .chars()
            .take(THREAD_NAME_LIMIT)
            .collect();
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

    pub fn vote(&mut self, message: MessageId, answer: u32) {
        if let Some(client) = self.client()
            && let Some(channel) = client.channel
        {
            client.session.vote(channel, message, answer);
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
            client.forwarding = client.channel.map(|channel| (channel, message));
            let mut switcher = Switcher::new();
            switcher.refresh(&client.session.cache());
            client.switcher = Some(switcher);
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
            && let Some(channel) = client.channel
        {
            client.highlight = None;
            client.session.jump_to_present(channel);
            client.refresh();
        }
    }

    pub fn jump_to(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut() {
            client.jump_to(message);
        }
    }

    pub fn load_older(&mut self) {
        if let Some(client) = self.client()
            && let Some(channel) = client.channel
        {
            client.session.load_history(channel);
        }
    }
}
