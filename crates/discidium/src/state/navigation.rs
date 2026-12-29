use discidium_core::http::ServerRequest;

use super::*;
use crate::snapshot::RailItem;

impl ClientScreen {
    pub(super) fn open_switcher(&mut self, errand: Errand, typed: &str) {
        let mut switcher = Switcher::new(errand, typed);
        switcher.refresh(&self.session.cache());
        self.switcher = Some(switcher);
    }

    pub(super) fn entrance(&self, guild: GuildId) -> Option<ChannelId> {
        let cache = self.session.cache();
        self.last_channels
            .get(&guild)
            .copied()
            .filter(|last| {
                cache
                    .channel(*last)
                    .is_some_and(|info| info.guild_id == Some(guild) && cache.can_view(info))
            })
            .or_else(|| snapshot::first_channel(&cache, guild, unix_ms()))
    }

    pub(super) fn history_event(&mut self, event: &ClientEvent) {
        let Some(channel) = self.channel else {
            return;
        };
        if let ClientEvent::ConversationRestored { channel: restored } = event {
            if channel == *restored {
                self.load_open_channel();
            }
            return;
        }
        if let ClientEvent::HistoryFailed {
            channel: failed,
            error,
        } = event
            && *failed == channel
        {
            self.history_error = Some((channel, error.clone()));
            return;
        }
        if matches!(event, ClientEvent::HistoryLoaded { channel: loaded } if *loaded == channel) {
            self.history_error = None;
        } else {
            let ClientEvent::Gateway(gateway) = event else {
                return;
            };
            let updated = matches!(gateway.as_ref(), Event::PassiveUpdate(update)
                if update.updated_channels.iter().any(|change| change.id == channel))
                || matches!(gateway.as_ref(), Event::GuildCreate(guild)
                    if self.place == Place::Guild(guild.id));
            if !updated {
                return;
            }
        }
        if self.online()
            && !self.hides_chat()
            && !self.is_locked()
            && self.session.cache().history_stale(channel)
        {
            self.session.open_history(channel);
        }
    }

    fn visit(&mut self, channel: ChannelId) {
        let guild = self
            .session
            .cache()
            .channel(channel)
            .and_then(|channel| channel.guild_id);
        self.place = guild.map_or(Place::Home, Place::Guild);
        self.open(channel);
    }
}

impl State {
    pub fn show_members(&self, rows: &std::ops::Range<usize>) {
        if let Some(client) = self.client()
            && client.online()
            && let (Place::Guild(guild), Some(channel)) = (client.place, client.channel)
        {
            client.session.show_members(guild, channel, rows);
        }
    }

    pub fn select_home(&mut self) {
        if let Some(client) = self.client_mut() {
            client.place = Place::Home;
            client.leave_channel();
            client.settings = None;
            client.search = None;
            client.refresh();
        }
    }

    pub fn select_guild(&mut self, guild: GuildId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.place = Place::Guild(guild);
        client.leave_channel();
        client.settings = None;
        client.search = None;
        if let Some(next) = client.entrance(guild) {
            client.open(next);
        } else {
            client.refresh();
        }
    }

    pub fn open_direct(&mut self, channel: ChannelId) {
        if let Some(client) = self.client_mut() {
            client.leave_channel();
            client.place = Place::Home;
            client.open(channel);
        }
    }

    pub fn show_friends(&mut self, tab: Option<crate::snapshot::FriendsTab>) {
        if let Some(client) = self.client_mut() {
            client.place = Place::Home;
            client.leave_channel();
            client.settings = None;
            client.search = None;
            if let Some(tab) = tab {
                client.friends_tab = tab;
            }
            client.refresh();
        }
    }

    pub fn friend_search(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => &mut client.friend_search,
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn reveal_account(&mut self) {
        if let Some(client) = self.client_mut() {
            client.revealed_account = !client.revealed_account;
        }
    }

    pub fn friend_field(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => &mut client.friend_field,
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn request_friend(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let username = client
            .friend_field
            .text
            .trim()
            .trim_start_matches('@')
            .to_lowercase();
        if username.is_empty() {
            return;
        }
        client.friend_field.clear();
        client.friends_tab = crate::snapshot::FriendsTab::Pending;
        client.session.request_friend(username);
    }

    pub fn accept_friend(&mut self, user: discidium_core::model::UserId) {
        if let Some(client) = self.client() {
            client.session.accept_friend(user);
        }
    }

    pub fn block(&mut self, user: discidium_core::model::UserId) {
        if let Some(client) = self.client_mut() {
            client.context = None;
            client.confirm = Some(Confirm::Block(user));
        }
    }

    pub fn unfriend(&mut self, user: discidium_core::model::UserId) {
        if let Some(client) = self.client_mut() {
            client.context = None;
            client.confirm = Some(Confirm::Unfriend(user));
        }
    }

    pub fn remove_friend(&mut self, user: discidium_core::model::UserId) {
        if let Some(client) = self.client() {
            client.session.remove_relationship(user);
        }
    }

    pub fn open_context(&mut self, target: ContextTarget, spot: Spot) {
        if let Some(client) = self.client_mut() {
            client.context = Some(target);
            client.spot = spot;
        }
    }

    pub fn close_confirm(&mut self) {
        if let Some(client) = self.client_mut() {
            client.confirm = None;
        }
    }

    pub fn confirm(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        match client.confirm.take() {
            Some(Confirm::Delete(message)) => {
                if let Some(channel) = client.channel {
                    client.session.delete_message(channel, message);
                }
            }
            Some(Confirm::EndPoll(message)) => {
                if let Some(channel) = client.channel {
                    client.session.end_poll(channel, message);
                }
            }
            Some(Confirm::HandOver(group, user)) => client.session.hand_over_group(group, user),
            Some(Confirm::RemoveFromGroup(group, user)) => {
                client.session.remove_from_group(group, user);
            }
            Some(Confirm::Leave(guild)) => client.session.leave_guild(guild),
            Some(Confirm::DeleteRole(guild, role)) => {
                client.manage.role = None;
                client
                    .session
                    .manage(ServerRequest::DeleteRole { guild, role }, None);
            }
            Some(Confirm::DeleteChannel(channel)) => {
                client
                    .session
                    .manage(ServerRequest::DeleteChannel { channel }, None);
            }
            Some(Confirm::Block(user)) => client.session.block(user),
            Some(Confirm::Unfriend(user)) => client.session.remove_relationship(user),
            None => {}
        }
    }

    pub fn toggle_category(&mut self, category: ChannelId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Place::Guild(guild) = client.place else {
            return;
        };
        let collapsed = client.session.cache().is_collapsed(category);
        client.session.set_collapsed(guild, category, !collapsed);
        client.refresh();
    }

    pub fn close_dm(&mut self, channel: ChannelId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.context = None;
        client.session.close_dm(channel);
        if client.channel == Some(channel) {
            client.leave_channel();
        }
        client.refresh();
        self.forget_conversation(channel);
    }

    pub fn scrolled_to_bottom(&mut self, at_bottom: bool) {
        if let Some(client) = self.client_mut() {
            if !at_bottom {
                client.keep_landing();
            }
            client.at_bottom = at_bottom;
        }
    }

    pub fn reload_history(&mut self) {
        if let Some(client) = self.client_mut() {
            client.load_open_channel();
        }
    }

    pub fn open_lightbox(&mut self, message: MessageId, attachment: usize) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(item) = client
            .message(message)
            .and_then(|message| message.attachments.get(attachment))
        else {
            return;
        };
        let Some(image) = item.full.clone() else {
            return;
        };
        let picture = Lightbox {
            image,
            preview: item.preview.as_ref().map(|preview| preview.url.clone()),
            original: Some(item.url.clone()),
            name: item.name.clone(),
        };
        self.open_picture(picture);
    }

    pub fn open_picture(&mut self, picture: Lightbox) {
        if let Some(client) = self.client_mut() {
            client.lightbox = Some(picture);
            self.request_images();
        }
    }

    pub fn close_lightbox(&mut self) {
        if let Some(client) = self.client_mut() {
            client.lightbox = None;
        }
    }

    pub fn leave_guild(&mut self, guild: GuildId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.context = None;
        client.confirm = Some(Confirm::Leave(guild));
    }

    pub fn open_join(&mut self) {
        if let Some(client) = self.client_mut() {
            let mut field = TextEdit::new("");
            field.focused = true;
            client.join = Some(JoinDialog { field, error: None });
        }
    }

    pub fn close_join(&mut self) {
        if let Some(client) = self.client_mut() {
            client.join = None;
        }
    }

    pub fn join_field(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => match &mut client.join {
                Some(join) => &mut join.field,
                None => &mut self.scratch,
            },
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn submit_join(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(join) = client.join.as_mut() else {
            return;
        };
        let Some(code) = crate::format::invite_code(&join.field.text) else {
            join.error = Some("That doesn't look like an invite link.".to_owned());
            return;
        };
        client.join = None;
        client.session.join_invite(code);
    }

    pub fn set_alerts(&mut self, guild: GuildId, level: u8) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.context = None;
        client.session.set_guild_alerts(guild, level);
        client.refresh();
    }

    pub fn close_context(&mut self) {
        if let Some(client) = self.client_mut() {
            client.context = None;
        }
    }

    pub fn mark_read(&mut self, target: ContextTarget) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.context = None;
        match target {
            ContextTarget::Guild(guild) => client.session.mark_guild_read(guild),
            ContextTarget::Channel(channel) => client.session.ack(channel),
            ContextTarget::Friend(_) | ContextTarget::Member(_) => {}
        }
        client.refresh();
    }

    pub fn toggle_mute(&mut self, target: ContextTarget) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.context = None;
        match target {
            ContextTarget::Guild(guild) => {
                let muted = client.session.cache().is_guild_muted(guild);
                client.session.set_guild_muted(guild, !muted);
            }
            ContextTarget::Channel(channel) => {
                let cache = client.session.cache();
                let muted = cache.is_channel_muted(channel);
                let guild = cache.channel(channel).and_then(|channel| channel.guild_id);
                drop(cache);
                if let Some(guild) = guild {
                    client.session.set_channel_muted(guild, channel, !muted);
                }
            }
            ContextTarget::Friend(_) | ContextTarget::Member(_) => {}
        }
        client.refresh();
    }

    pub fn toggle_pins(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.pins_open = !client.pins_open;
        client.hide_profile();
        if client.pins_open
            && client.online()
            && let Some(channel) = client.channel
        {
            client.session.load_pins(channel);
        }
        client.refresh();
    }

    pub fn rail_item_seen(&mut self, key: &str, visible: bool) {
        if let Some(client) = self.client_mut() {
            if visible {
                client.rail_seen.insert(key.to_owned());
            } else {
                client.rail_seen.remove(key);
            }
        }
    }

    pub fn toggle_folder(&mut self, folder: i64) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.open_folders.insert(folder) {
            return;
        }
        client.open_folders.remove(&folder);
        for item in &client.snapshot.rail {
            if let RailItem::Folder(closed) = item
                && closed.id == folder
            {
                for guild in &closed.guilds {
                    client
                        .rail_seen
                        .remove(&crate::view::rail::guild_key(guild.id));
                }
            }
        }
    }

    pub fn select_channel(&mut self, channel: ChannelId) {
        if let Some(client) = self.client_mut() {
            client.open(channel);
        }
    }

    pub fn focus_composer(&mut self) {
        if let Some(client) = self.client_mut() {
            client.composer.focused = true;
        }
    }

    pub fn escape(&mut self) -> bool {
        if self.call_screen.devices.take().is_some() {
            return true;
        }
        if self.listening.volume_open.take().is_some() {
            return true;
        }
        let Some(client) = self.client_mut() else {
            return false;
        };
        if client.message_text.take().is_some() {
            return true;
        }
        if client.confirm.is_none()
            && (client.emoji.is_none() || client.poll.is_none())
            && client.put_down_poll()
        {
            client.composer.focused = true;
            return true;
        }
        if std::mem::take(&mut client.attach_menu) {
            return true;
        }
        if client.form.take().is_some() {
            client.composer.focused = true;
            return true;
        }
        if client.manage.check.is_some()
            || (client.manage.dialog.is_some() && client.confirm.is_none())
        {
            return client.close_manage_layer();
        }
        if client.confirm.is_none()
            && let Some(edit) = &mut client.group_edit
        {
            if edit.adding.take().is_none() {
                client.group_edit = None;
                client.composer.focused = true;
            }
            return true;
        }
        if client.group.take().is_some() {
            return true;
        }
        if client.confirm.take().is_some() || client.lightbox.take().is_some() {
            return true;
        }
        if client.dismiss_user_card() || std::mem::take(&mut client.managing_accounts) {
            return true;
        }
        if client.close_manage_layer() {
            return true;
        }
        if client.switcher.take().is_some() {
            client.keep_landing();
            return true;
        }
        if client.settings.take().is_some() {
            return true;
        }
        if client.emoji.is_some() {
            self.close_emoji();
            return true;
        }
        if client.context.take().is_some() {
            return true;
        }

        if client.menu.take().is_some() {
            return true;
        }
        if client.dismiss_profile() {
            return true;
        }
        if self.leave_full_screen() {
            return true;
        }
        let Some(client) = self.client_mut() else {
            return false;
        };
        if client.search.take().is_some() || client.pins_open {
            client.pins_open = false;
            client.refresh();
            return true;
        }

        if client
            .voice_note
            .as_ref()
            .is_some_and(|note| Some(note.channel) == client.channel)
        {
            self.discard_recording();
            return true;
        }
        let Some(client) = self.client_mut() else {
            return false;
        };
        if client.draft == Draft::Message {
            return self.hide_chat();
        }
        self.cancel_draft();
        true
    }

    pub fn toggle_switcher(&mut self) {
        if self
            .client()
            .is_some_and(|client| client.switcher.is_some())
        {
            self.close_switcher();
        } else {
            self.open_switcher("");
        }
    }

    pub fn find_someone(&mut self) {
        self.open_switcher("@");
    }

    fn close_switcher(&mut self) {
        if let Some(client) = self.client_mut() {
            client.switcher = None;
        }
    }

    fn open_switcher(&mut self, typed: &str) {
        if let Some(client) = self.client_mut() {
            client.open_switcher(Errand::Visit, typed);
        }
    }

    pub fn choose_landing(&mut self) {
        if let Some(client) = self.client_mut() {
            client.open_switcher(Errand::Landing, "");
        }
    }

    pub fn switcher_field(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => match &mut client.switcher {
                Some(switcher) => &mut switcher.query,
                None => &mut self.scratch,
            },
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn step_switcher(&mut self, down: bool, tx: &mut Tx) {
        if let Some(switcher) = self
            .client_mut()
            .and_then(|client| client.switcher.as_mut())
        {
            switcher.step(down);
            if let Some(target) = switcher.chosen() {
                tx.scroll_into_view(target.key());
            }
        }
    }

    pub fn pick(&mut self, target: Option<Target>) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let open = client.switcher.as_ref();
        let errand = open.map_or(Errand::Visit, |switcher| switcher.errand);
        let Some(target) = target.or_else(|| open?.chosen()) else {
            return;
        };
        client.switcher = None;
        let channel = match target {
            Target::Channel(channel) => channel,
            Target::Person(user) => {
                client.session.open_dm(user);
                return;
            }
        };
        match errand {
            Errand::Visit => self.reveal_channel(channel),
            Errand::Forward(source, message) => {
                client.session.forward(source, message, channel);
            }
            Errand::Landing => self.land_on(channel),
        }
    }

    pub fn shortcut(&mut self, event: &rune::KeyEvent) -> bool {
        if event.key == rune::Key::Command('k') {
            self.toggle_switcher();
            return true;
        }
        if event.mods.shift && event.key == rune::Key::Command('m') {
            self.toggle_microphone();
            return true;
        }
        if event.mods.shift && event.key == rune::Key::Command('d') {
            self.toggle_deafen();
            return true;
        }
        if event.key == rune::Key::Escape {
            return self.escape();
        }
        let forward = event.key == rune::Key::Down;
        if !event.mods.alt || !(forward || event.key == rune::Key::Up) {
            return false;
        }

        if event.mods.ctrl {
            self.step_guild(forward);
        } else {
            self.step_channel(forward, event.mods.shift);
        }
        true
    }

    fn step_channel(&mut self, forward: bool, unread_only: bool) {
        let Some(client) = self.client() else {
            return;
        };
        let items: Vec<&crate::snapshot::ChannelItem> = client
            .snapshot
            .channels
            .iter()
            .filter(|item| item.openable)
            .collect();
        let current = items
            .iter()
            .position(|item| Some(item.id) == client.channel);
        let candidates: Box<dyn Iterator<Item = (usize, &&crate::snapshot::ChannelItem)>> =
            if forward {
                Box::new(
                    items
                        .iter()
                        .enumerate()
                        .skip(current.map_or(0, |index| index + 1)),
                )
            } else {
                Box::new(
                    items
                        .iter()
                        .enumerate()
                        .take(current.unwrap_or(items.len()))
                        .rev(),
                )
            };
        let next = candidates
            .map(|(_, item)| item)
            .find(|item| !unread_only || item.unread || item.mentions > 0)
            .map(|item| item.id);
        if let Some(next) = next {
            self.select_channel(next);
        }
    }

    fn step_guild(&mut self, forward: bool) {
        let Some(client) = self.client() else {
            return;
        };
        let mut places = vec![Place::Home];
        places.extend(client.snapshot.guilds().map(|guild| Place::Guild(guild.id)));
        let current = places
            .iter()
            .position(|place| *place == client.place)
            .unwrap_or_default();
        let next = if forward {
            places.get(current + 1)
        } else {
            current.checked_sub(1).and_then(|index| places.get(index))
        };
        match next.copied() {
            Some(Place::Home) => self.select_home(),
            Some(Place::Guild(guild)) => self.select_guild(guild),
            None => {}
        }
    }

    pub fn show_settings(&mut self, page: Option<SettingsPage>) {
        if page == Some(SettingsPage::Voice) {
            self.list_devices();
        }
        if page == Some(SettingsPage::Profile) {
            self.open_profile_edit();
        }
        if let Some(client) = self.client_mut() {
            client.settings = page;
            client.revealed_account = false;
            client.open_plugin = None;
            client.user_card = None;
        }
    }

    pub fn open_link(&mut self, channel: ChannelId, message: Option<MessageId>) -> bool {
        let known = self
            .client()
            .is_some_and(|client| client.session.cache().channel(channel).is_some());
        if !known {
            return false;
        }
        let Some(client) = self.client_mut() else {
            return false;
        };
        if client.channel != Some(channel) {
            client.visit(channel);
        }
        if let Some(message) = message {
            client.jump_to(message);
        }
        true
    }

    pub fn open_mentioned(&mut self, channel: ChannelId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let cache = client.session.cache();
        let problem = match cache.channel(channel) {
            None => Some("That channel was deleted, or you don't have access to it."),
            Some(known) if !cache.can_view(known) => Some("You don't have access to that channel."),
            Some(known) if !known.kind.has_text() && !known.kind.has_posts() => {
                Some("That kind of channel can't be opened.")
            }
            Some(_) => None,
        };
        drop(cache);
        match problem {
            Some(problem) => client.notice = Some(problem.to_owned()),
            None => client.visit(channel),
        }
    }

    pub fn reveal_channel(&mut self, channel: ChannelId) {
        let known = |client: &ClientScreen| client.session.cache().channel(channel).is_some();
        if !self.client().is_some_and(known) && self.behind.as_deref().is_some_and(known) {
            self.cancel_add_account();
        }
        let Some(client) = self.client_mut() else {
            return;
        };
        client.visit(channel);
        rune_notify::bring_to_front();
    }
}
