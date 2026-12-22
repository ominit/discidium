use std::borrow::Cow;

use discidium_core::ConnectionState;
use rune::{Color, Cursor, El, GrowthSpec, ScrollSpec, Tx, col, el, memo, row, text, text_input};

use super::message::{Picker, RowView, message_row};

use super::palette;
use super::switcher::switcher_panel;
use crate::images::Images;
use crate::palette::{BODY, Palette, SMALL, TITLE};
use crate::snapshot::{ChannelView, Place};

use crate::state::completion::{Completion, ItemKind};

use crate::state::{ClientScreen, Draft, State};

const TOP_ROW: &str = "history-top";

pub fn view(client: &ClientScreen, platforms: bool, images: &Images, p: &Palette) -> El {
    let mut pane = col()
        .key("chat")
        .on_drop_files(
            |s: &mut State, files: &[std::path::PathBuf], _tx: &mut Tx| {
                s.upload(files.to_vec());
            },
        )
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(p.chat);
    if let Some(banner) = banner(&client.connection, p) {
        pane = pane.child(banner);
    }
    if let Some(notice) = &client.notice {
        pane = pane.child(
            row()
                .key("notice")
                .w_full()
                .h(28.0)
                .px(16.0)
                .gap(12.0)
                .center_y()
                .fill(p.danger)
                .cursor(Cursor::Pointer)
                .role("button")
                .label("Dismiss")
                .on_press(|s: &mut State| s.dismiss_notice())
                .child(
                    text(notice.as_str())
                        .font(SMALL)
                        .color(Color::WHITE)
                        .truncate(),
                )
                .child(text("Dismiss").font(SMALL).color(Color::WHITE)),
        );
    }
    if let Some(switcher) = &client.switcher {
        return pane.child(switcher_panel(switcher, client.forwarding.is_some(), p));
    }
    let Some(channel) = &client.snapshot.channel else {
        if client.place == Place::Home {
            return pane.child(super::friends::view(client, platforms, images, p));
        }
        return pane.child(
            col().key("no-channel").w_full().grow(1.0).center().child(
                text("Pick a channel to start chatting.")
                    .font(BODY)
                    .color(p.muted),
            ),
        );
    };
    let pane = pane.child(header(client, channel, p));
    if let Some(forum) = &channel.forum {
        return pane.child(super::forum::view(forum, p));
    }
    let pane = pane.child(messages(channel, p));

    let pane = if channel.detached {
        pane.child(
            row()
                .key("detached-bar")
                .w_full()
                .h(32.0)
                .px(16.0)
                .center_y()
                .justify_between()
                .fill(p.rail)
                .child(
                    text("You're viewing older messages")
                        .font(SMALL)
                        .color(p.muted),
                )
                .child(
                    row()
                        .key("jump-present")
                        .h(24.0)
                        .px(10.0)
                        .center_y()
                        .radius(4.0)
                        .fill(p.accent)
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label("Jump to present")
                        .focusable(true)
                        .on_press(|s: &mut State| s.jump_to_present())
                        .child(text("Jump to present").font(SMALL).color(Color::WHITE)),
                ),
        )
    } else {
        pane
    };
    pane.child(typing(client, channel, p))
        .child(composer(client, channel, images, p))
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

fn header(client: &ClientScreen, channel: &ChannelView, p: &Palette) -> El {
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
    header = header.child(el().grow(1.0));
    if client.session.capabilities().search {
        header = header.child(
            text_input(&client.search_field, SMALL)
                .key("search")
                .placeholder("Search", p.faint)
                .color(p.text)
                .w(180.0)
                .px(8.0)
                .py(6.0)
                .radius(4.0)
                .fill(p.rail)
                .on_edit(|s: &mut State| s.search_field())
                .on_submit(|s: &mut State, _tx| s.submit_search()),
        );
    }
    header.child(
        el().key("pins-button")
            .size(32.0, 32.0)
            .radius(4.0)
            .center()
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Pinned messages")
            .focusable(true)
            .on_press(|s: &mut State| s.toggle_pins())
            .child(text("📌").font(BODY).color(p.muted)),
    )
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
                let client = s.client();
                let menu = client.and_then(|client| client.menu);
                let picking = client.and_then(|client| client.react_picker);
                let confirming = client.and_then(|client| client.confirm_delete);
                channel.messages.get(index - 1).map_or_else(el, |message| {
                    let image = message.avatar.as_deref().and_then(|url| s.images.get(url));
                    let view = RowView {
                        show_platforms,
                        menu_open: menu == Some(message.id),
                        confirming: confirming == Some(message.id),
                        image,
                        revealed: client
                            .is_some_and(|client| client.revealed.contains(&message.id)),
                        previews: message
                            .attachments
                            .iter()
                            .map(|attachment| {
                                attachment
                                    .preview
                                    .as_ref()
                                    .and_then(|preview| s.images.get(&preview.url))
                            })
                            .collect(),
                        emojis: message
                            .formatted
                            .emojis
                            .iter()
                            .map(|(_, _, emoji)| s.images.get(&emoji.url()))
                            .collect(),
                        reactions: message
                            .reactions
                            .iter()
                            .map(|reaction| {
                                reaction.image.as_deref().and_then(|url| s.images.get(url))
                            })
                            .collect(),
                        images: &s.images,
                        compact: s.compact,
                        threadable: channel.threadable,
                        can_pin: channel.can_pin,
                        can_moderate: channel.can_moderate,
                        highlighted: client
                            .is_some_and(|client| client.highlight == Some(message.id)),
                        picker: (picking == Some(message.id)).then(|| Picker {
                            choices: &channel.reaction_choices,
                            images: channel
                                .reaction_choices
                                .iter()
                                .map(|choice| {
                                    choice.image.as_deref().and_then(|url| s.images.get(url))
                                })
                                .collect(),
                        }),
                    };
                    memo(
                        message.key.as_str(),
                        (
                            message.version,
                            show_platforms,
                            (view.menu_open, view.highlighted, view.compact),
                            view.confirming,
                            view.image.is_some(),
                            view.revealed,
                            view.previews.iter().filter(|image| image.is_some()).count(),
                            view.emojis.iter().filter(|image| image.is_some()).count(),
                            view.reactions
                                .iter()
                                .filter(|image| image.is_some())
                                .count(),
                            view.picker.as_ref().map(|picker| {
                                picker.images.iter().filter(|image| image.is_some()).count()
                            }),
                            message
                                .embeds
                                .iter()
                                .flat_map(|embed| [&embed.image, &embed.thumbnail])
                                .flatten()
                                .map(|preview| &preview.url)
                                .chain(message.stickers.iter().map(|(_, url)| url))
                                .chain(message.component_previews().map(|preview| &preview.url))
                                .filter(|url| s.images.get(url).is_some())
                                .count(),
                        ),
                        || message_row(message, &view, palette()),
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

fn typing(client: &ClientScreen, channel: &ChannelView, p: &Palette) -> El {
    let over = client.characters_left();
    let side = match over {
        Some(left) if left < 0 => text(left.to_string()).font(SMALL).color(p.danger),
        Some(left) => text(left.to_string()).font(SMALL).color(p.muted),
        None => text(channel.slowmode.clone().unwrap_or_default())
            .font(SMALL)
            .color(p.faint),
    };
    row()
        .key("typing")
        .w_full()
        .h(20.0)
        .px(16.0)
        .center_y()
        .justify_between()
        .gap(12.0)
        .child(
            text(channel.typing.clone().unwrap_or_default())
                .font(SMALL)
                .color(p.muted)
                .truncate(),
        )
        .child(side.key("composer-note"))
}

fn completion_list(completion: &Completion, images: &Images, p: &Palette) -> El {
    col()
        .key("completion")
        .w_full()
        .padding(8.0)
        .gap(2.0)
        .radius(8.0)
        .fill(p.sidebar)
        .children(completion.items.iter().enumerate().map(|(index, item)| {
            let mut entry = row()
                .key(format!("completion-{index}"))
                .w_full()
                .h(36.0)
                .px(8.0)
                .gap(10.0)
                .center_y()
                .radius(4.0)
                .fill(if index == completion.index {
                    p.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("option")
                .label(item.label.clone())
                .on_press(move |s: &mut State| s.pick_completion(index));
            let image = item.avatar.as_deref().and_then(|url| images.get(url));
            match item.kind {
                ItemKind::Person => {
                    entry = entry.child(super::avatar(
                        &crate::format::initials(item.label.trim_start_matches('@')),
                        item.seed,
                        24.0,
                        image,
                    ));
                }
                ItemKind::Emoji => {
                    let face = image.map_or_else(
                        || el().size(24.0, 24.0),
                        |image| el().size(24.0, 24.0).pixels(image.pixels()),
                    );
                    entry = entry.child(face);
                }
                ItemKind::Glyph => {
                    entry = entry.child(text(item.tag.as_str()).font(TITLE).color(p.text));
                }
                ItemKind::Channel | ItemKind::Command | ItemKind::Everyone => {}
            }
            entry = entry.child(text(item.label.as_str()).font(BODY).color(p.text));
            if let Some(detail) = &item.detail {
                entry = entry.child(
                    text(detail.as_str())
                        .font(SMALL)
                        .color(p.faint)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                );
            }
            entry
        }))
}

fn composer(client: &ClientScreen, channel: &ChannelView, images: &Images, p: &Palette) -> El {
    let mut area = col().w_full().px(16.0).pb(16.0);
    if let Some(panel) = &client.emoji {
        area = area.child(super::emoji::view(panel, p));
    }
    if channel.joinable {
        return area.child(
            row()
                .key("thread-join-bar")
                .w_full()
                .padding(12.0)
                .center_y()
                .justify_between()
                .radius(8.0)
                .fill(p.sidebar)
                .child(text("You aren't in this thread.").font(BODY).color(p.muted))
                .child(
                    row()
                        .key("join-thread")
                        .h(28.0)
                        .px(12.0)
                        .center_y()
                        .radius(4.0)
                        .fill(p.accent)
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label("Join thread")
                        .focusable(true)
                        .on_press(|s: &mut State| s.join_thread())
                        .child(text("Join thread").font(SMALL).color(Color::WHITE)),
                ),
        );
    }

    if !channel.can_send {
        return area.child(
            row()
                .key("read-only")
                .w_full()
                .padding(12.0)
                .radius(8.0)
                .fill(p.sidebar)
                .child(
                    text("You don't have permission to send messages in this channel.")
                        .font(BODY)
                        .color(p.muted),
                ),
        );
    }
    let draft = match &client.draft {
        Draft::Message => None,
        Draft::Reply { author, .. } => Some(format!("Replying to {author}")),
        Draft::Edit { .. } => Some("Editing message".to_owned()),
    };
    if let Some(label) = draft {
        area = area.child(
            row()
                .key("draft-bar")
                .w_full()
                .h(32.0)
                .px(12.0)
                .center_y()
                .justify_between()
                .radius(8.0)
                .fill(p.sidebar)
                .child(text(label).font(SMALL).color(p.muted).grow(1.0))
                .children(match client.draft {
                    Draft::Reply { ping, .. } => Some(
                        row()
                            .key("reply-ping")
                            .h(24.0)
                            .px(8.0)
                            .center_y()
                            .radius(4.0)
                            .hover(p.hover)
                            .cursor(Cursor::Pointer)
                            .role("switch")
                            .label("Mention the author")
                            .focusable(true)
                            .on_press(|s: &mut State| s.toggle_reply_ping())
                            .child(
                                text(if ping { "@ On" } else { "@ Off" })
                                    .font(SMALL)
                                    .color(if ping { p.link } else { p.faint }),
                            ),
                    ),
                    Draft::Message | Draft::Edit { .. } => None,
                })
                .child(
                    row()
                        .key("cancel-draft")
                        .h(24.0)
                        .px(8.0)
                        .center_y()
                        .radius(4.0)
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label("Cancel")
                        .focusable(true)
                        .on_press(|s: &mut State| s.cancel_draft())
                        .child(text("Cancel").font(SMALL).color(p.text)),
                ),
        );
    }
    if let Some(completion) = &client.completion {
        area = area.child(completion_list(completion, images, p).mb(8.0));
    }
    let emoji: std::collections::HashMap<String, rune::Pixels> = client
        .composer
        .pills()
        .filter_map(|(_, tag)| {
            let inner = tag.strip_prefix('<')?.strip_suffix('>')?;
            let url = crate::markdown::Emoji::parse(inner)?.url();
            Some((tag.to_owned(), images.get(&url)?.pixels().clone()))
        })
        .collect();

    let input = text_input(&client.composer, BODY)
        .key("composer")
        .placeholder(channel.placeholder.as_str(), p.faint)
        .color(p.text)
        .w_full()
        .padding(12.0)
        .radius(8.0)
        .fill(p.input)
        .on_edit(|s: &mut State| s.composer_field())
        .on_input_change(|s: &mut State, _tx: &mut Tx| s.composer_changed())
        .on_input_paste(
            |s: &mut State, content: &rune::ClipboardContent, _tx: &mut Tx| s.paste(content),
        )
        .on_input_selection(|s: &mut State, _tx: &mut Tx| s.composer_changed())
        .on_input_key(|s: &mut State, event: &rune::KeyEvent, _tx: &mut Tx| {
            s.completion_key(&event.key)
                || (event.key == rune::Key::Up && !event.mods.alt && s.edit_last())
                || s.shortcut(event)
        })
        .on_submit(|s: &mut State, _tx| s.send())
        .pill_inline_image(move |tag| {
            emoji
                .get(tag)
                .map(|pixels| rune::InlineImage::new(pixels.clone(), 20.0, 16.0, 4.0))
        });
    area.child(
        row()
            .w_full()
            .gap(8.0)
            .child(input.grow(1.0).shrink().min_w(0.0))
            .child(
                el().key("emoji-button")
                    .size(44.0, 44.0)
                    .self_end()
                    .radius(8.0)
                    .center()
                    .fill(p.input)
                    .hover(p.hover)
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label("Emoji")
                    .focusable(true)
                    .on_press(|s: &mut State| s.toggle_emoji())
                    .child(text("😀").font(TITLE).color(p.muted)),
            ),
    )
}
