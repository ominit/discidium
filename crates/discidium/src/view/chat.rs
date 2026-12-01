use std::borrow::Cow;

use discidium_core::ConnectionState;
use rune::tok::TextStyle;
use rune::{
    Color, Cursor, El, GrowthSpec, Link, PointerPress, ScrollSpec, Span, Tx, col, el, memo, rich,
    row, text, text_input,
};

use super::{avatar, palette};
use crate::markdown::{Rendered, Style};
use crate::palette::{BODY, LABEL, NAME, Palette, SMALL, TITLE};
use crate::snapshot::{ChannelView, Delivery, EmbedItem, MessageItem};
use crate::state::{ClientScreen, Draft, State};
use crate::switcher::Switcher;
use discidium_core::model::MessageId;

const TOP_ROW: &str = "history-top";

pub fn view(client: &ClientScreen, p: &Palette) -> El {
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
        return pane.child(switcher_panel(switcher, p));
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
                let client = s.client();
                let menu = client.and_then(|client| client.menu);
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
                    };
                    memo(
                        message.key.as_str(),
                        (
                            message.version,
                            show_platforms,
                            view.menu_open,
                            view.confirming,
                            view.image.is_some(),
                            view.revealed,
                            view.previews.iter().filter(|image| image.is_some()).count(),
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

struct RowView<'a> {
    show_platforms: bool,
    menu_open: bool,
    confirming: bool,
    image: Option<&'a rune::image::Image>,
    previews: Vec<Option<&'a rune::image::Image>>,
    revealed: bool,
}

fn preview_size(points: u32) -> f32 {
    f32::from(u16::try_from(points).unwrap_or(u16::MAX))
}

fn message_row(message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    let show_platforms = view.show_platforms;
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
        let mut formatted = message.formatted.clone();
        if message.edited {
            let start = formatted.text.len();
            formatted.text.push_str(" (edited)");
            formatted
                .styles
                .push((start, formatted.text.len(), Style::Strike));
        }
        let hide = (!view.revealed).then_some(message.id);
        body = body.child(styled(&formatted, BODY, content_color, hide, p).selectable(true));
    }
    for embed in &message.embeds {
        body = body.child(embed_card(embed, p));
    }
    for (attachment, loaded) in message.attachments.iter().zip(&view.previews) {
        body = body.child(match (&attachment.preview, loaded) {
            (Some(preview), Some(image)) => el()
                .size(preview_size(preview.width), preview_size(preview.height))
                .radius(4.0)
                .pixels(image.pixels()),
            (Some(preview), None) => el()
                .size(preview_size(preview.width), preview_size(preview.height))
                .radius(4.0)
                .fill(p.sidebar),
            (None, _) => text(format!("📎 {}", attachment.name))
                .font(SMALL)
                .color(p.accent)
                .truncate(),
        });
    }
    if !message.reactions.is_empty() {
        let id = message.id;
        body =
            body.child(
                row().pt(4.0).gap(4.0).flex_wrap().children(
                    message
                        .reactions
                        .iter()
                        .enumerate()
                        .map(|(index, reaction)| {
                            row()
                                .key(format!("reaction-{id}-{index}"))
                                .h(24.0)
                                .px(8.0)
                                .gap(6.0)
                                .center_y()
                                .radius(8.0)
                                .fill(if reaction.me {
                                    p.accent.alpha(0.25)
                                } else {
                                    p.sidebar
                                })
                                .border(
                                    1.0,
                                    if reaction.me {
                                        p.accent
                                    } else {
                                        Color::TRANSPARENT
                                    },
                                )
                                .hover(p.hover)
                                .cursor(Cursor::Pointer)
                                .role("button")
                                .label(format!("{} {}", reaction.label, reaction.count))
                                .on_press(move |s: &mut State| s.toggle_reaction(id, index))
                                .child(text(reaction.label.as_str()).font(SMALL).color(p.text))
                                .child(text(reaction.count.to_string()).font(SMALL).color(p.text))
                        }),
                ),
            );
    }
    if let Delivery::Failed(error) = &message.delivery {
        body = body.child(
            text(format!("Not sent: {error}"))
                .font(SMALL)
                .color(p.danger)
                .wrap(),
        );
        let id = message.id;
        body = body.child(
            row()
                .pt(4.0)
                .gap(6.0)
                .child(
                    action(format!("retry-{id}"), "Retry", p.text, p)
                        .on_press(move |s: &mut State| s.retry(id)),
                )
                .child(
                    action(format!("discard-{id}"), "Discard", p.muted, p)
                        .on_press(move |s: &mut State| s.discard(id)),
                ),
        );
    }
    if view.menu_open {
        body = body.child(actions(message, view.confirming, p));
    }
    let gutter = if message.header {
        avatar(&message.initials, message.author_id.get(), 40.0, view.image)
    } else {
        el().w(40.0)
    };
    let id = message.id;
    let line = row()
        .w_full()
        .px(16.0)
        .pt(if message.header { 16.0 } else { 2.0 })
        .pb(2.0)
        .gap(16.0)
        .fill(if view.menu_open {
            p.hover
        } else {
            Color::TRANSPARENT
        })
        .hover(p.hover)
        .on_secondary_press(move |s: &mut State, _press: PointerPress, _tx: &mut Tx| {
            s.toggle_message_menu(id);
        })
        .child(gutter)
        .child(body);
    let mut entry = col().key(message.key.as_str()).w_full();
    if let Some(day) = &message.day {
        entry = entry.child(
            row()
                .w_full()
                .px(16.0)
                .pt(20.0)
                .gap(8.0)
                .center_y()
                .child(el().h(1.0).grow(1.0).fill(p.separator_line))
                .child(text(day.as_str()).font(LABEL).color(p.faint))
                .child(el().h(1.0).grow(1.0).fill(p.separator_line)),
        );
    }
    entry.child(line)
}

fn action(key: String, label: &str, color: Color, p: &Palette) -> El {
    row()
        .key(key)
        .h(26.0)
        .px(10.0)
        .center_y()
        .radius(4.0)
        .fill(p.input)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .child(text(label.to_owned()).font(SMALL).color(color))
}

fn actions(message: &MessageItem, confirming: bool, p: &Palette) -> El {
    let id = message.id;
    let raw = message.raw.clone();
    let mut bar = row()
        .key("message-actions")
        .pt(4.0)
        .gap(6.0)
        .child(
            action(format!("reply-{id}"), "Reply", p.text, p)
                .on_press(move |s: &mut State| s.reply_to(id)),
        )
        .child(
            action(format!("copy-{id}"), "Copy text", p.text, p).on_press_tx(
                move |s: &mut State, tx: &mut Tx| {
                    tx.copy(raw.clone());
                    s.toggle_message_menu(id);
                },
            ),
        );
    if !message.own {
        let author = message.author_id;
        bar = bar.child(
            action(format!("dm-{id}"), "Message", p.text, p)
                .on_press(move |s: &mut State| s.open_dm(author)),
        );
    }
    if message.own {
        bar = bar
            .child(
                action(format!("edit-{id}"), "Edit", p.text, p)
                    .on_press(move |s: &mut State| s.start_edit(id)),
            )
            .child(
                action(
                    format!("delete-{id}"),
                    if confirming {
                        "Click again to delete"
                    } else {
                        "Delete"
                    },
                    p.danger,
                    p,
                )
                .on_press(move |s: &mut State| s.delete(id)),
            );
    }
    bar.child(
        action(format!("close-{id}"), "Close", p.muted, p)
            .on_press(move |s: &mut State| s.toggle_message_menu(id)),
    )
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
    let mut area = col().w_full().px(16.0).pb(16.0);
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
                .child(text(label).font(SMALL).color(p.muted))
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
    area.child(
        text_input(&client.composer, BODY)
            .key("composer")
            .placeholder(channel.placeholder.as_str(), p.faint)
            .color(p.text)
            .w_full()
            .padding(12.0)
            .radius(8.0)
            .fill(p.input)
            .on_edit(|s: &mut State| s.composer_field())
            .on_input_key(|s: &mut State, event: &rune::KeyEvent, _tx: &mut Tx| {
                (event.key == rune::Key::Up && s.edit_last()) || s.shortcut(event)
            })
            .on_submit(|s: &mut State, _tx| s.send()),
    )
}

fn styled(
    rendered: &Rendered,
    font: TextStyle,
    color: Color,
    hide_spoilers: Option<MessageId>,
    p: &Palette,
) -> El {
    let spans = rendered
        .styles
        .iter()
        .map(|&(start, end, style)| {
            let span = Span::new(start, end);
            match style {
                Style::Bold => span.bold(),
                Style::Italic => Span {
                    italic: true,
                    ..span
                },
                Style::Underline => Span {
                    underline: Some(color),
                    ..span
                },
                Style::Strike => Span {
                    color: Some(p.faint),
                    ..span
                },
                Style::Code => Span {
                    mono: true,
                    bg: Some(p.rail),
                    bg_pad: 2.0,
                    ..span
                },
                Style::Spoiler => Span {
                    bg: Some(p.rail),
                    bg_pad: 1.0,
                    color: hide_spoilers.map(|_| p.rail),
                    ..span
                },
                Style::Link => Span {
                    color: Some(p.link),
                    underline: Some(p.link),
                    ..span
                },
            }
        })
        .collect();
    let mut element = rich(rendered.text.clone(), spans)
        .font(font)
        .color(color)
        .wrap();
    let mut linked = false;
    for &(start, end, style) in &rendered.styles {
        if style == Style::Link
            && let Some(url) = rendered.text.get(start..end)
        {
            element = element.link(Link::new(start..end, url));
            linked = true;
        }
        if style == Style::Spoiler
            && let Some(message) = hide_spoilers
        {
            element = element.link(Link::new(start..end, format!("spoiler:{message}")));
            linked = true;
        }
    }
    if linked {
        element = element.on_link(|s: &mut State, url: &str, tx: &mut Tx| {
            if let Some(message) = url.strip_prefix("spoiler:").and_then(|id| id.parse().ok()) {
                s.reveal_spoilers(message);
            } else if let Err(error) = tx.open_url(url) {
                tracing::warn!(%error, "could not open the link");
            }
        });
    }
    element
}

fn embed_card(embed: &EmbedItem, p: &Palette) -> El {
    let accent = embed
        .color
        .and_then(|color| rune::color::hex(&format!("#{color:06x}")))
        .unwrap_or(p.faint);
    let mut card = col()
        .max_w(520.0)
        .padding(12.0)
        .gap(4.0)
        .radius(4.0)
        .fill(p.sidebar)
        .border_sides([0.0, 0.0, 0.0, 4.0], accent);
    for (line, font, color) in [
        (&embed.provider, SMALL, p.muted),
        (&embed.author, NAME, p.text),
        (&embed.title, NAME, p.link),
    ] {
        if let Some(line) = line {
            card = card.child(text(line.as_str()).font(font).color(color).wrap());
        }
    }
    if let Some(description) = &embed.description {
        card = card.child(styled(description, SMALL, p.text, None, p));
    }
    for (name, value) in &embed.fields {
        card = card.child(
            col()
                .pt(4.0)
                .gap(2.0)
                .child(text(name.as_str()).font(LABEL).color(p.text).wrap())
                .child(styled(value, SMALL, p.text, None, p)),
        );
    }
    if let Some(footer) = &embed.footer {
        card = card.child(text(footer.as_str()).font(SMALL).color(p.faint).wrap());
    }
    card
}

fn switcher_panel(switcher: &Switcher, p: &Palette) -> El {
    let input = text_input(&switcher.query, TITLE)
        .single_line()
        .key("switcher-input")
        .placeholder("Where would you like to go?", p.faint)
        .color(p.text)
        .w_full()
        .padding(12.0)
        .radius(8.0)
        .fill(p.input)
        .on_edit(|s: &mut State| s.switcher_field())
        .on_input_key(|s: &mut State, event: &rune::KeyEvent, _tx: &mut Tx| {
            if event.key == rune::Key::Up {
                s.step_switcher(false);
                true
            } else if event.key == rune::Key::Down {
                s.step_switcher(true);
                true
            } else {
                s.shortcut(event)
            }
        })
        .on_submit(|s: &mut State, _tx| s.pick(None));
    let hits = switcher.hits.iter().enumerate().map(|(index, hit)| {
        let channel = hit.channel;
        row()
            .key(format!("switch-{channel}"))
            .w_full()
            .h(40.0)
            .px(12.0)
            .gap(12.0)
            .center_y()
            .radius(4.0)
            .fill(if index == switcher.selected {
                p.selected
            } else {
                Color::TRANSPARENT
            })
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(hit.label.clone())
            .on_press(move |s: &mut State| s.pick(Some(channel)))
            .child(text(hit.label.as_str()).font(BODY).color(p.text).truncate())
            .child(
                text(hit.place.as_str())
                    .font(SMALL)
                    .color(p.faint)
                    .truncate(),
            )
    });
    col()
        .key("switcher")
        .w_full()
        .max_w(640.0)
        .self_center()
        .padding(24.0)
        .gap(8.0)
        .child(input)
        .children(hits)
        .child(
            text("Ctrl+K or Cmd+K opens this. Use the arrow keys and Enter, or Escape to close.")
                .font(SMALL)
                .color(p.faint),
        )
}
