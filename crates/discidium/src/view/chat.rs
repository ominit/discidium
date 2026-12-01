use std::borrow::Cow;

use discidium_core::ConnectionState;
use rune::{Color, Cursor, El, GrowthSpec, ScrollSpec, col, el, memo, row, text, text_input};

use super::{avatar, palette};
use crate::palette::{BODY, NAME, Palette, SMALL, TITLE};
use crate::snapshot::{ChannelView, Delivery, MessageItem};
use crate::state::{ClientScreen, State};

const TOP_ROW: &str = "history-top";

pub fn view(client: &ClientScreen, p: &Palette) -> El {
    let mut pane = col()
        .key("chat")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(p.chat);
    if let Some(banner) = banner(&client.connection, p) {
        pane = pane.child(banner);
    }
    let Some(channel) = &client.snapshot.channel else {
        return pane.child(
            col().key("no-channel").w_full().grow(1.0).center().child(
                text("Pick a channel to start chatting.")
                    .font(BODY)
                    .color(p.muted),
            ),
        );
    };
    pane.child(header(channel, p))
        .child(messages(channel, p))
        .child(typing(channel, p))
        .child(composer(client, channel, p))
}

fn banner(connection: &ConnectionState, p: &Palette) -> Option<El> {
    let (message, color) = match connection {
        ConnectionState::Connected => return None,
        ConnectionState::Connecting => ("Connecting to Discord...".to_owned(), p.accent),
        ConnectionState::Reconnecting { reason } => (format!("Reconnecting ({reason})"), p.idle),
        ConnectionState::Failed { reason } => (format!("Disconnected: {reason}"), p.danger),
    };
    Some(
        row()
            .key("connection-banner")
            .w_full()
            .h(28.0)
            .px(16.0)
            .center_y()
            .fill(color)
            .child(text(message).font(SMALL).color(Color::WHITE).truncate()),
    )
}

fn header(channel: &ChannelView, p: &Palette) -> El {
    let mut header = row()
        .key("chat-header")
        .w_full()
        .h(48.0)
        .px(16.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .child(text(channel.title.as_str()).font(TITLE).color(p.text));
    if let Some(topic) = &channel.topic {
        header = header.child(
            text(topic.as_str())
                .font(SMALL)
                .color(p.muted)
                .truncate()
                .shrink()
                .min_w(0.0),
        );
    }
    header
}

fn messages(channel: &ChannelView, _p: &Palette) -> El {
    let count = channel.messages.len() + 1;
    let rows = col()
        .key("message-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            44.0,
            |s: &State, index| -> Cow<'_, str> {
                if index == 0 {
                    return Cow::Borrowed(TOP_ROW);
                }
                s.client()
                    .and_then(|client| client.snapshot.channel.as_ref())
                    .and_then(|channel| channel.messages.get(index - 1))
                    .map_or_else(
                        || Cow::Owned(format!("row-{index}")),
                        |message| Cow::Borrowed(message.key.as_str()),
                    )
            },
            |s: &State, index| {
                let Some(channel) = s
                    .client()
                    .and_then(|client| client.snapshot.channel.as_ref())
                else {
                    return el();
                };
                if index == 0 {
                    return top_row(channel, palette());
                }
                let show_platforms = s.platform_indicators;
                channel.messages.get(index - 1).map_or_else(el, |message| {
                    memo(
                        message.key.as_str(),
                        (message.version, show_platforms),
                        || message_row(message, show_platforms, palette()),
                    )
                })
            },
        );
    col()
        .key("messages")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::stick_bottom())
        .child(rows)
}

fn top_row(channel: &ChannelView, p: &Palette) -> El {
    if channel.reached_start || !channel.history_loaded {
        let message = if channel.history_loaded {
            format!("This is the start of {}.", channel.title)
        } else {
            "Loading messages...".to_owned()
        };
        return row()
            .key(TOP_ROW)
            .w_full()
            .px(16.0)
            .pt(24.0)
            .pb(8.0)
            .child(text(message).font(SMALL).color(p.faint));
    }
    row().key(TOP_ROW).w_full().px(16.0).pt(16.0).pb(8.0).child(
        row()
            .key("load-older")
            .h(28.0)
            .px(12.0)
            .center_y()
            .radius(14.0)
            .fill(p.input)
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Load older messages")
            .focusable(true)
            .on_press(|s: &mut State| s.load_older())
            .child(text("Load older messages").font(SMALL).color(p.text)),
    )
}

fn message_row(message: &MessageItem, show_platforms: bool, p: &Palette) -> El {
    let content_color = match message.delivery {
        Delivery::Sent => p.text,
        Delivery::Pending => p.muted,
        Delivery::Failed(_) => p.danger,
    };
    let mut body = col().grow(1.0).shrink().min_w(0.0).gap(2.0);
    if message.header {
        let mut heading = row()
            .gap(8.0)
            .center_y()
            .child(text(message.author.as_str()).font(NAME).color(p.text));
        if show_platforms && !message.platforms.is_empty() {
            heading = heading.child(super::sidebar::platform_badges(&message.platforms, p));
        }
        body = body.child(heading.child(text(message.time.as_str()).font(SMALL).color(p.faint)));
    }
    if let Some(reply) = &message.reply {
        body = body.child(
            text(format!("↪ {reply}"))
                .font(SMALL)
                .color(p.muted)
                .truncate(),
        );
    }
    if !message.content.is_empty() {
        let mut content = message.content.clone();
        if message.edited {
            content.push_str(" (edited)");
        }
        body = body.child(
            text(content)
                .font(BODY)
                .color(content_color)
                .wrap()
                .selectable(true),
        );
    }
    for attachment in &message.attachments {
        body = body.child(
            text(format!("📎 {attachment}"))
                .font(SMALL)
                .color(p.accent)
                .truncate(),
        );
    }
    if let Delivery::Failed(error) = &message.delivery {
        body = body.child(
            text(format!("Not sent: {error}"))
                .font(SMALL)
                .color(p.danger)
                .wrap(),
        );
    }
    let gutter = if message.header {
        avatar(&message.initials, message.author_id.get(), 40.0)
    } else {
        el().w(40.0)
    };
    row()
        .key(message.key.as_str())
        .w_full()
        .px(16.0)
        .pt(if message.header { 16.0 } else { 2.0 })
        .pb(2.0)
        .gap(16.0)
        .hover(p.hover)
        .child(gutter)
        .child(body)
}

fn typing(channel: &ChannelView, p: &Palette) -> El {
    row()
        .key("typing")
        .w_full()
        .h(20.0)
        .px(16.0)
        .center_y()
        .child(
            text(channel.typing.clone().unwrap_or_default())
                .font(SMALL)
                .color(p.muted)
                .truncate(),
        )
}

fn composer(client: &ClientScreen, channel: &ChannelView, p: &Palette) -> El {
    row().w_full().px(16.0).pb(16.0).child(
        text_input(&client.composer, BODY)
            .key("composer")
            .placeholder(channel.placeholder.as_str(), p.faint)
            .color(p.text)
            .w_full()
            .padding(12.0)
            .radius(8.0)
            .fill(p.input)
            .on_edit(|s: &mut State| s.composer_field())
            .on_submit(|s: &mut State, _tx| s.send()),
    )
}
