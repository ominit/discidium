use std::borrow::Cow;
use std::hash::{DefaultHasher, Hash, Hasher};

use discidium_core::ConnectionState;
use discidium_plugin::Reach;
use rune::{Color, Cursor, El, GrowthSpec, ScrollSpec, Tx, col, el, icon, memo, row, text};

use super::components::Voting;
use super::controls::{Tone, button, empty, spinner, with_scroll_bar};
use super::message::{RowView, message_row};
use super::sidebar::channel_icon;
use super::{avatar, palette};
use crate::icons;
use crate::images::Images;
use crate::markdown::render_with;
use crate::palette::{BODY, HEADLINE, Palette, SMALL_STRONG};
use crate::snapshot::{CacheNames, ChannelLook, ChannelView, ListStatus};
use crate::state::{ClientScreen, State};

pub(super) fn view(s: &State, client: &ClientScreen, channel: &ChannelView, p: &Palette) -> El {
    let pane = pane().h_full();
    if let Some(forum) = &channel.forum {
        if !client.online()
            && forum.posts.rows.is_empty()
            && forum.posts.status != ListStatus::Loaded
        {
            return pane.child(offline(p));
        }
        return pane.child(super::forum::view(channel.id, forum, client.online(), p));
    }
    let pane = pane.on_layout_tx(|s: &mut State, [_, _, width, height], tx: &mut Tx| {
        s.measure_room(width, height);
        if s.call_here().is_none() {
            tx.live_only();
        }
    });
    pane.children(super::private_call::stage(s, client, channel, p))
        .child(messages(client, channel, p))
        .child(super::composer::view(s, client, channel, p))
}

fn pane() -> El {
    col()
        .key("chat")
        .on_drop_files(
            |s: &mut State, files: &[std::path::PathBuf], _tx: &mut Tx| {
                s.stage(files.to_vec());
            },
        )
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .w_full()
        .min_h(0.0)
}

pub(super) fn beside_call(
    s: &State,
    client: &ClientScreen,
    channel: &ChannelView,
    p: &Palette,
) -> El {
    pane()
        .child(messages(client, channel, p))
        .child(super::composer::view(s, client, channel, p))
}

pub(super) fn no_channel(p: &Palette) -> El {
    col()
        .key("no-channel")
        .grow(1.0)
        .h_full()
        .center()
        .child(empty(
            &icons::HASH,
            "No text channels",
            "You don't have access to any text channels in this server.",
            p,
        ))
}

pub(super) fn notices(client: &ClientScreen, p: &Palette) -> Vec<El> {
    let mut bars = Vec::new();
    let connection = match &client.connection {
        ConnectionState::Connected => None,
        ConnectionState::Connecting if client.snapshot.me.is_some() => Some((
            "Showing saved messages. Connecting to Discord…".to_owned(),
            false,
        )),
        ConnectionState::Connecting => Some(("Connecting to Discord".to_owned(), false)),
        ConnectionState::Reconnecting { .. } => {
            Some(("Connection lost. Reconnecting".to_owned(), false))
        }
        ConnectionState::Failed { reason } => Some((format!("Disconnected: {reason}"), true)),
    };
    if let Some((message, failed)) = connection {
        let mut bar = row()
            .key("connection-banner")
            .w_full()
            .h(34.0)
            .gap(8.0)
            .center()
            .fill(if failed { p.danger } else { p.card });
        if !failed {
            bar = bar.child(spinner(14.0, p));
        }
        bars.push(bar.child(text(message).font(SMALL_STRONG).color(p.heading).truncate()));
    }
    if let Some(notice) = &client.notice {
        bars.push(
            row()
                .key("notice")
                .w_full()
                .min_h(36.0)
                .py(6.0)
                .pl(16.0)
                .pr(8.0)
                .gap(10.0)
                .center_y()
                .fill(p.danger)
                .role("alert")
                .child(icon(&icons::ALERT, 16.0).color(Color::WHITE))
                .child(
                    text(notice.as_str())
                        .font(SMALL_STRONG)
                        .color(Color::WHITE)
                        .wrap_anywhere()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(
                    el().key("dismiss-notice")
                        .size(26.0, 26.0)
                        .radius(6.0)
                        .center()
                        .hover(p.selected)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label("Dismiss")
                        .focusable(true)
                        .on_press(|s: &mut State| s.dismiss_notice())
                        .child(icon(&icons::CLOSE, 16.0).color(Color::WHITE)),
                ),
        );
    }
    bars
}

fn row_at(s: &State, index: usize) -> El {
    let Some((client, channel)) = s
        .client()
        .and_then(|client| Some((client, client.snapshot.channel.as_ref()?)))
    else {
        return el();
    };
    if index == 0 {
        return top_row(client, channel, &s.images, palette());
    }
    let Some(message) = channel.messages.get(index - 1) else {
        return el();
    };
    let words = |text: &str| {
        let today = client.today();
        let cache = client.session.cache();
        let guild = cache.channel(channel.id).and_then(|open| open.guild_id);
        let shown = render_with(
            text,
            &CacheNames::new(&cache, guild).with_times(&today).names(),
        );
        drop(cache);
        shown
    };
    let view = RowView {
        channel,
        every_tool: client.every_tool,
        pointed_tool: client
            .pointed_tool
            .filter(|(id, _)| *id == message.id)
            .map(|(_, tool)| tool),
        show_platforms: s.settings.platform_indicators,
        role_colors: s.settings.role_colors,
        plugins: &s.plugins,
        words: &words,
        compact: s.settings.compact,
        menu_open: client.menu == Some(message.id),
        highlighted: client.highlight == Some(message.id),
        media_links: s.settings.media_links,
        voting: Voting {
            ballot: client.ballots.get(&message.id),
            allowed: client.session.kind() == discidium_core::AccountKind::User,
        },
        revealed: client.revealed.contains(&message.id),
        translation: client
            .translations
            .get(&message.id)
            .map(crate::state::message_text::Inline::line),
        sound: (
            s.listening
                .now
                .as_ref()
                .filter(|now| now.what.message == message.id),
            s.listening.speed,
            s.settings.voice.file_volume,
        ),
        images: &s.images,
    };
    let loaded = message
        .images(s.plugins.reaches(&Reach::Reactions))
        .filter(|(url, _)| s.images.is_loaded(url))
        .count();
    let quick = {
        let mut hasher = DefaultHasher::new();
        for choice in &channel.reaction_choices {
            let image = choice.image.as_deref();
            (&choice.label, image.map(|url| s.images.is_loaded(url))).hash(&mut hasher);
        }
        hasher.finish()
    };
    let playing = {
        let mut hasher = DefaultHasher::new();
        if message.attachments.iter().any(|item| item.sound.is_some()) {
            let (now, speed, volume) = view.sound;
            (speed, volume == 0).hash(&mut hasher);
            let now = now.map(|now| {
                let times = (now.at.to_bits(), now.length.map(f64::to_bits));
                (
                    times,
                    now.what.index,
                    now.playing,
                    now.is_loading(),
                    &now.problem,
                )
            });
            now.hash(&mut hasher);
        }
        hasher.finish()
    };
    let faces = message
        .formatted
        .faces()
        .filter(|url| s.images.face(url).is_some())
        .count();
    memo(
        message.key.as_str(),
        (
            message.version,
            (
                view.menu_open,
                view.every_tool,
                view.pointed_tool,
                view.highlighted,
                view.compact,
            ),
            (
                view.revealed,
                view.translation,
                view.show_platforms,
                view.role_colors,
                view.media_links,
                s.plugins.revision(),
            ),
            loaded,
            faces,
            quick,
            playing,
            view.voting.ballot.cloned(),
        ),
        || message_row(message, &view, palette()),
    )
}

fn offline(p: &Palette) -> El {
    empty(
        &icons::CHAT,
        "Not available offline",
        "Connect to Discord to load this conversation.",
        p,
    )
    .key("not-cached")
}

fn messages(client: &ClientScreen, channel: &ChannelView, p: &Palette) -> El {
    let key = channel.list_key();
    let area = col().w_full().grow(1.0).shrink().min_h(0.0);
    if !channel.history_loaded
        && channel.messages.is_empty()
        && (client.online() || !channel.reached_start)
    {
        if !client.online() {
            return area.child(offline(p));
        }
        let failed = client
            .history_error
            .as_ref()
            .filter(|(failed, _)| *failed == channel.id);
        return area.key(key).child(match failed {
            Some((_, error)) => col()
                .key("history-error")
                .w_full()
                .grow(1.0)
                .center()
                .child(
                    empty(&icons::ALERT, "Messages didn't load", error, p)
                        .grow(0.0)
                        .pb(16.0),
                )
                .child(
                    button("retry-history", "Try again", Tone::Secondary, p)
                        .on_press(|s: &mut State| s.reload_history()),
                ),
            None => col()
                .key("history-loading")
                .w_full()
                .grow(1.0)
                .center()
                .child(spinner(28.0, p)),
        });
    }
    let rows = col()
        .key(ChannelView::ROWS)
        .w_full()
        .pb(4.0)
        .growth(GrowthSpec::default())
        .virtual_rows(
            channel.messages.len() + 1,
            44.0,
            |s: &State, index| -> Cow<'_, str> {
                if index == 0 {
                    return Cow::Borrowed(ChannelView::TOP_ROW);
                }
                s.client()
                    .and_then(|client| client.snapshot.channel.as_ref())
                    .and_then(|channel| channel.messages.get(index - 1))
                    .map_or_else(
                        || Cow::Owned(format!("row-{index}")),
                        |message| Cow::Borrowed(message.key.as_str()),
                    )
            },
            row_at,
        );
    let id = channel.id;
    let list = col()
        .key(key.as_str())
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::stick_bottom())
        .on_mount(move |s: &mut State, tx| s.restore_reading_place(id, tx))
        .on_scroll_offset_state(move |s: &mut State, pos, tx| {
            s.remember_reading_place(id, pos, tx);
        })
        .on_at_bottom(|s: &mut State, at_bottom| s.scrolled_to_bottom(at_bottom))
        .child(rows);
    let mut conversation = col()
        .key("conversation")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .child(with_scroll_bar(list, p));
    if channel.detached {
        conversation = conversation.child(
            jump_button("jump-present", "Jump to present", p)
                .on_press(|s: &mut State, _tx: &mut Tx| s.jump_to_present()),
        );
    } else if !client.at_bottom {
        conversation =
            conversation
                .child(jump_button("scroll-bottom", "Newest messages", p).on_press(
                    move |_s: &mut State, tx: &mut Tx| tx.scroll_to_bottom(key.as_str()),
                ));
    }
    let mut area = area.child(conversation);
    if !channel.history_loaded
        && client
            .history_error
            .as_ref()
            .is_some_and(|(id, _)| *id == channel.id)
    {
        area = area.child(
            row()
                .key("stale-history")
                .w_full()
                .center()
                .gap(8.0)
                .py(6.0)
                .fill(p.card)
                .child(
                    text("Couldn't refresh messages")
                        .font(SMALL_STRONG)
                        .color(p.text)
                        .shrink()
                        .truncate(),
                )
                .child(
                    button("retry-history", "Try again", Tone::Secondary, p)
                        .on_press(|s: &mut State| s.reload_history()),
                ),
        );
    }

    area
}

fn jump_button(key: &str, label: &str, p: &Palette) -> El {
    row()
        .key(key.to_owned())
        .h(34.0)
        .pl(12.0)
        .pr(14.0)
        .gap(6.0)
        .center_y()
        .radius(17.0)
        .fill(p.popover)
        .border(1.0, p.outline)
        .shadow(4.0, 14.0, p.shadow)
        .hover(p.hover)
        .press(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .pin(None, None, Some(20.0), Some(12.0))
        .child(icon(&icons::ARROW_DOWN, 16.0).color(p.text))
        .child(text(label.to_owned()).font(SMALL_STRONG).color(p.text))
}

fn top_row(client: &ClientScreen, channel: &ChannelView, images: &Images, p: &Palette) -> El {
    if !channel.history_loaded && client.online() || !client.online() && !channel.reached_start {
        return el().key(ChannelView::TOP_ROW).h(1.0);
    }
    if !channel.reached_start {
        let top = row().key(ChannelView::TOP_ROW).w_full().h(56.0).center();
        if client
            .history_error
            .as_ref()
            .is_some_and(|(id, _)| *id == channel.id)
        {
            return top
                .gap(8.0)
                .child(
                    text("Older messages didn't load")
                        .font(SMALL_STRONG)
                        .color(p.text)
                        .shrink()
                        .truncate(),
                )
                .child(
                    button("retry-older", "Try again", Tone::Secondary, p)
                        .on_press(|s: &mut State| s.load_older()),
                );
        }
        let oldest = channel
            .messages
            .first()
            .map(|message| message.id.get())
            .unwrap_or_default();
        return top.child(
            el().key(format!("load-older-{oldest}"))
                .size(24.0, 24.0)
                .center()
                .on_visible(|s: &mut State, visible, _tx: &mut Tx| {
                    if visible {
                        s.load_older();
                    }
                })
                .child(spinner(20.0, p)),
        );
    }
    let (title, detail) = match channel.look {
        ChannelLook::Person | ChannelLook::Group => (
            channel.title.clone(),
            format!(
                "This is the beginning of your messages with {}.",
                channel.title
            ),
        ),
        ChannelLook::Thread => (
            channel.title.clone(),
            "This is the start of the thread.".to_owned(),
        ),
        ChannelLook::Voice => (
            channel.title.clone(),
            "This is the voice channel's text chat.".to_owned(),
        ),
        ChannelLook::Text
        | ChannelLook::Announcement
        | ChannelLook::Forum
        | ChannelLook::Category => (
            format!("Welcome to #{}", channel.title),
            format!("This is the start of the #{} channel.", channel.title),
        ),
    };
    let picture = match &channel.person {
        Some(person) => avatar(
            &person.initials,
            person.id.get(),
            72.0,
            person.avatar.as_deref().and_then(|url| images.get(url)),
        ),
        None => el()
            .size(60.0, 60.0)
            .radius(30.0)
            .center()
            .fill(p.card)
            .child(icon(channel_icon(channel.look), 30.0).color(p.heading)),
    };
    col()
        .key(ChannelView::TOP_ROW)
        .w_full()
        .px(16.0)
        .pt(32.0)
        .pb(8.0)
        .gap(6.0)
        .child(picture.mb(6.0))
        .child(text(title).font(HEADLINE).color(p.heading).wrap_anywhere())
        .child(text(detail).font(BODY).color(p.muted).wrap_anywhere())
}
