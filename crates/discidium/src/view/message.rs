use rune::tok::TextStyle;
use rune::{
    Color, Cursor, El, InlineImage, Link, PointerPress, Span, Tx, col, el, rich, row, text,
};

use discidium_core::model::MessageId;

use super::avatar;
use crate::markdown::{Rendered, Style, Syntax};
use crate::palette::{BADGE, BODY, LABEL, NAME, Palette, SMALL, TITLE};

use crate::images::Images;
use crate::snapshot::{Delivery, EmbedItem, MessageItem, Preview, ReactionChoice};

use crate::state::State;

pub(super) struct RowView<'a> {
    pub(super) show_platforms: bool,
    pub(super) menu_open: bool,
    pub(super) confirming: bool,
    pub(super) image: Option<&'a rune::image::Image>,
    pub(super) previews: Vec<Option<&'a rune::image::Image>>,
    pub(super) emojis: Vec<Option<&'a rune::image::Image>>,
    pub(super) reactions: Vec<Option<&'a rune::image::Image>>,
    pub(super) picker: Option<Picker<'a>>,
    pub(super) images: &'a Images,
    pub(super) highlighted: bool,
    pub(super) compact: bool,
    pub(super) threadable: bool,
    pub(super) can_pin: bool,
    pub(super) can_moderate: bool,

    pub(super) revealed: bool,
}

pub(super) struct Picker<'a> {
    pub(super) choices: &'a [ReactionChoice],
    pub(super) images: Vec<Option<&'a rune::image::Image>>,
}

fn picker(id: MessageId, picker: &Picker<'_>, p: &Palette) -> El {
    row()
        .key(format!("picker-{id}"))
        .pt(4.0)
        .gap(4.0)
        .flex_wrap()
        .max_w(560.0)
        .children(picker.choices.iter().zip(&picker.images).enumerate().map(
            |(index, (choice, image))| {
                let face = image.map_or_else(
                    || text(choice.label.as_str()).font(BODY).color(p.text),
                    |image| el().size(22.0, 22.0).pixels(image.pixels()),
                );
                row()
                    .key(format!("pick-{id}-{index}"))
                    .h(34.0)
                    .min_w(34.0)
                    .px(6.0)
                    .radius(6.0)
                    .center()
                    .fill(p.sidebar)
                    .hover(p.hover)
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label(choice.label.clone())
                    .on_press(move |s: &mut State| s.react(id, index))
                    .child(face)
            },
        ))
        .child(
            action(format!("more-emoji-{id}"), "More", p.text, p)
                .h(34.0)
                .on_press(move |s: &mut State| s.react_with_any(id)),
        )
}

#[derive(Clone, Copy, Default)]
struct Emojis<'a> {
    images: &'a [Option<&'a rune::image::Image>],
    jumbo: bool,
}

pub(super) fn preview_size(points: u32) -> f32 {
    f32::from(u16::try_from(points).unwrap_or(u16::MAX))
}

fn blocked_row(message: &MessageItem, p: &Palette) -> El {
    let label = match message.blocked {
        1 => "1 message from someone you blocked".to_owned(),
        count => format!("{count} messages from people you blocked"),
    };
    row()
        .w_full()
        .pl(72.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .child(text(label).font(SMALL).color(p.faint))
        .child(
            action(format!("show-blocked-{}", message.id), "Show", p.text, p)
                .on_press(|s: &mut State| s.show_blocked()),
        )
}

pub(super) fn message_row(message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    if message.blocked > 0 {
        return separated(message, blocked_row(message, p), p);
    }
    let show_platforms = view.show_platforms;
    let content_color = match message.delivery {
        Delivery::Sent => p.text,
        Delivery::Pending => p.muted,
        Delivery::Failed(_) => p.danger,
    };
    let mut body = col().grow(1.0).shrink().min_w(0.0).gap(2.0);
    let author = message.author_id;
    let author_name = || {
        el().key(format!("author-{}", message.id))
            .cursor(Cursor::Pointer)
            .role("button")
            .label(message.author.clone())
            .on_press(move |s: &mut State| s.open_profile(author))
            .child(
                text(message.author.as_str()).font(NAME).color(
                    message
                        .author_color
                        .and_then(super::discord_color)
                        .unwrap_or(p.text),
                ),
            )
    };
    if message.header && !view.compact {
        let mut heading = row().gap(8.0).center_y().child(author_name());
        if show_platforms && !message.platforms.is_empty() {
            heading = heading.child(super::sidebar::platform_badges(&message.platforms, p));
        }
        body = body.child(heading.child(text(message.time.as_str()).font(SMALL).color(p.faint)));
    }
    if let Some(reply) = &message.reply {
        let mut line = row().key(format!("reply-to-{}", message.id)).child(
            text(format!("↪ {reply}"))
                .font(SMALL)
                .color(p.muted)
                .truncate(),
        );
        if let Some(target) = message.reply_to {
            line = line
                .cursor(Cursor::Pointer)
                .role("link")
                .label(format!("Jump to {reply}"))
                .on_press(move |s: &mut State| s.jump_to(target));
        }
        body = body.child(line);
    }
    if message.forwarded {
        body = body.child(text("↪ Forwarded").font(SMALL).color(p.muted));
    }
    if !message.content.is_empty() {
        let emojis = Emojis {
            images: &view.emojis,
            jumbo: message.formatted.only_emoji(),
        };
        let mut formatted = message.formatted.clone();
        if message.edited {
            let start = formatted.text.len();
            formatted.text.push_str(" (edited)");
            formatted
                .styles
                .push((start, formatted.text.len(), Style::Strike));
        }
        let hide = (!view.revealed).then_some(message.id);
        let content = styled(&formatted, BODY, content_color, hide, emojis, p).selectable(true);
        body = if view.compact {
            body.child(
                row()
                    .gap(8.0)
                    .child(author_name())
                    .child(content.grow(1.0).shrink().min_w(0.0)),
            )
        } else {
            body.child(content)
        };
    } else if view.compact {
        body = body.child(author_name());
    }
    for (name, url) in &message.stickers {
        let frame = el().size(160.0, 160.0).radius(4.0);
        body = body.child(match view.images.get(url) {
            Some(image) => frame.pixels(image.pixels()).role("img").label(name.clone()),
            None => frame
                .fill(p.sidebar)
                .center()
                .child(text(name.as_str()).font(SMALL).color(p.muted)),
        });
    }
    for embed in &message.embeds {
        body = body.child(embed_card(embed, view.images, p));
    }
    for item in &message.components {
        body = body.child(super::components::component(
            message.id,
            item,
            view.images,
            p,
        ));
    }
    if let Some(poll) = &message.poll {
        body = body.child(super::components::poll_card(message.id, poll, p));
    }
    for (index, (attachment, loaded)) in message.attachments.iter().zip(&view.previews).enumerate()
    {
        let url = attachment.url.clone();
        let viewable = attachment.full.is_some();
        let id = message.id;
        if attachment.spoiler && !view.revealed {
            let (width, height) = attachment
                .preview
                .as_ref()
                .map_or((200.0, 60.0), |preview| {
                    (preview_size(preview.width), preview_size(preview.height))
                });
            body = body.child(
                el().key(format!("file-{id}-{index}"))
                    .size(width, height)
                    .radius(4.0)
                    .fill(p.rail)
                    .center()
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label("Show spoiler")
                    .on_press(move |s: &mut State| s.reveal_spoilers(id))
                    .child(text("SPOILER").font(LABEL).color(p.text)),
            );
            continue;
        }
        let item = match (&attachment.preview, loaded) {
            (Some(preview), Some(image)) => el()
                .size(preview_size(preview.width), preview_size(preview.height))
                .radius(4.0)
                .pixels(image.pixels()),
            (Some(preview), None) => el()
                .size(preview_size(preview.width), preview_size(preview.height))
                .radius(4.0)
                .fill(p.sidebar),
            (None, _) => row()
                .w_full()
                .max_w(400.0)
                .padding(12.0)
                .gap(10.0)
                .center_y()
                .radius(6.0)
                .fill(p.sidebar)
                .border(1.0, p.separator)
                .child(text("📄").font(TITLE).color(p.muted))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text(attachment.name.as_str())
                                .font(BODY)
                                .color(p.link)
                                .truncate(),
                        )
                        .child(text(attachment.size.as_str()).font(SMALL).color(p.faint)),
                ),
        };
        body = body.child(
            item.key(format!("file-{}-{index}", message.id))
                .cursor(Cursor::Pointer)
                .role("link")
                .label(format!("Open {}", attachment.name))
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    if viewable {
                        s.open_lightbox(id, index);
                    } else if let Err(error) = tx.open_url(&url) {
                        tracing::warn!(%error, "could not open the attachment");
                    }
                }),
        );
    }
    if !message.reactions.is_empty() {
        let id = message.id;
        body = body.child(
            row().pt(4.0).gap(4.0).flex_wrap().children(
                message
                    .reactions
                    .iter()
                    .zip(&view.reactions)
                    .enumerate()
                    .map(|(index, (reaction, image))| {
                        let face = image.map_or_else(
                            || text(reaction.label.as_str()).font(SMALL).color(p.text),
                            |image| el().size(18.0, 18.0).pixels(image.pixels()),
                        );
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
                            .child(face)
                            .child(text(reaction.count.to_string()).font(SMALL).color(p.text))
                    }),
            ),
        );
    }
    if message.private {
        body = body.child(text("Only you can see this.").font(SMALL).color(p.faint));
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
        body = body.child(actions(message, view, p));
    }
    if let Some(choices) = &view.picker {
        body = body.child(picker(message.id, choices, p));
    }
    let gutter = if view.compact {
        el().w(40.0)
            .pt(3.0)
            .child(text(message.clock.as_str()).font(SMALL).color(p.faint))
    } else if message.header {
        let author = message.author_id;
        el().size(40.0, 40.0)
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut State| s.open_profile(author))
            .child(avatar(
                &message.initials,
                message.author_id.get(),
                40.0,
                view.image,
            ))
    } else {
        el().w(40.0)
    };
    let id = message.id;
    let line = row()
        .w_full()
        .px(16.0)
        .pt(if message.header && !view.compact {
            16.0
        } else {
            2.0
        })
        .pb(2.0)
        .gap(16.0)
        .fill(if view.menu_open || view.highlighted {
            p.hover
        } else if message.mentioned {
            p.idle.alpha(0.1)
        } else {
            Color::TRANSPARENT
        })
        .border_sides(
            [0.0, 0.0, 0.0, 2.0],
            if message.mentioned {
                p.idle
            } else {
                Color::TRANSPARENT
            },
        )
        .hover(p.hover)
        .on_secondary_press(move |s: &mut State, _press: PointerPress, _tx: &mut Tx| {
            s.toggle_message_menu(id);
        })
        .child(gutter)
        .child(body);
    separated(message, line, p)
}

fn separated(message: &MessageItem, line: El, p: &Palette) -> El {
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
    if message.new_divider {
        entry = entry.child(
            row()
                .key(format!("new-{}", message.id))
                .w_full()
                .pl(16.0)
                .pt(12.0)
                .gap(4.0)
                .center_y()
                .child(el().h(1.0).grow(1.0).fill(p.danger))
                .child(
                    row()
                        .h(14.0)
                        .px(4.0)
                        .radius(4.0)
                        .center()
                        .fill(p.danger)
                        .child(text("NEW").font(BADGE).color(Color::WHITE)),
                ),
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

fn actions(message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    let id = message.id;
    let raw = message.raw.clone();
    let link = message.link.clone();

    let mut bar = row()
        .key("message-actions")
        .flex_wrap()
        .pt(4.0)
        .gap(6.0)
        .child(
            action(format!("reply-{id}"), "Reply", p.text, p)
                .on_press(move |s: &mut State| s.reply_to(id)),
        )
        .child(
            action(format!("react-{id}"), "React", p.text, p)
                .on_press(move |s: &mut State| s.open_react_picker(id)),
        )
        .child(
            action(format!("copy-{id}"), "Copy text", p.text, p).on_press_tx(
                move |s: &mut State, tx: &mut Tx| {
                    tx.copy(raw.clone());
                    s.toggle_message_menu(id);
                },
            ),
        )
        .child(
            action(format!("unread-{id}"), "Mark unread", p.text, p)
                .on_press(move |s: &mut State| s.mark_unread(id)),
        )
        .child(
            action(format!("link-{id}"), "Copy link", p.text, p).on_press_tx(
                move |s: &mut State, tx: &mut Tx| {
                    tx.copy(link.clone());
                    s.toggle_message_menu(id);
                },
            ),
        );
    if view.threadable && message.delivery == Delivery::Sent {
        bar = bar.child(
            action(format!("thread-{id}"), "Start thread", p.text, p)
                .on_press(move |s: &mut State| s.start_thread(id)),
        );
    }
    if message.delivery == Delivery::Sent {
        bar = bar.child(
            action(format!("forward-{id}"), "Forward", p.text, p)
                .on_press(move |s: &mut State| s.start_forward(id)),
        );
    }
    if view.can_pin && message.delivery == Delivery::Sent {
        let pinned = message.pinned;
        bar = bar.child(
            action(
                format!("pin-{id}"),
                if pinned { "Unpin" } else { "Pin" },
                p.text,
                p,
            )
            .on_press(move |s: &mut State| s.set_pinned(id, !pinned)),
        );
    }
    if !message.own {
        let author = message.author_id;
        bar = bar.child(
            action(format!("dm-{id}"), "Message", p.text, p)
                .on_press(move |s: &mut State| s.open_dm(author)),
        );
    }
    if message.editable() {
        bar = bar.child(
            action(format!("edit-{id}"), "Edit", p.text, p)
                .on_press(move |s: &mut State| s.start_edit(id)),
        );
    }
    if message.own || view.can_moderate {
        bar = bar.child(
            action(
                format!("delete-{id}"),
                if view.confirming {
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

fn styled(
    rendered: &Rendered,
    font: TextStyle,
    color: Color,
    hide_spoilers: Option<MessageId>,
    emojis: Emojis<'_>,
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
                Style::Mention => Span {
                    bg: Some(p.accent.alpha(0.3)),
                    bg_pad: 1.0,
                    weight: Some(500.0),
                    ..span
                },
                Style::Heading(level) => Span {
                    weight: Some(700.0),
                    size: Some(match level {
                        1 => 22.0,
                        2 => 19.0,
                        _ => 17.0,
                    }),
                    ..span
                },
                Style::Subtext => Span {
                    size: Some(12.0),
                    color: Some(p.faint),
                    ..span
                },
                Style::QuoteBar => Span {
                    color: Some(p.faint),
                    weight: Some(700.0),
                    ..span
                },
                Style::Syntax(kind) => Span {
                    color: Some(syntax_color(kind)),
                    ..span
                },
            }
        })
        .collect();
    let mut element = rich(rendered.text.clone(), spans)
        .font(font)
        .color(color)
        .wrap();
    let size = if emojis.jumbo { 48.0 } else { 22.0 };
    for (&(start, end, _), image) in rendered.emojis.iter().zip(emojis.images) {
        if let Some(image) = image {
            element = element.inline_image(
                start..end,
                InlineImage::new(image.pixels().clone(), size, size * 0.8, size * 0.2),
            );
        }
    }
    let mut linked = false;
    for &(start, end, style) in &rendered.styles {
        if style == Style::Link
            && let Some(url) = rendered.link_target(start, end)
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
                return;
            }
            let opened = crate::format::message_link(url)
                .is_some_and(|(channel, message)| s.open_link(channel, message));
            if !opened && let Err(error) = tx.open_url(url) {
                tracing::warn!(%error, "could not open the link");
            }
        });
    }
    element
}

pub(super) fn media(preview: &Preview, images: &Images, scale: f32, p: &Palette) -> El {
    let width = super::message::preview_size(preview.width) * scale;
    let height = super::message::preview_size(preview.height) * scale;
    let frame = el().size(width, height).radius(4.0);
    match images.get(&preview.url) {
        Some(image) => frame.pixels(image.pixels()),
        None => frame.fill(p.input),
    }
}

fn syntax_color(kind: Syntax) -> Color {
    let (lightness, chroma, hue) = match kind {
        Syntax::Keyword => (0.72, 0.14, 310.0),
        Syntax::String => (0.76, 0.12, 145.0),
        Syntax::Comment => (0.6, 0.02, 250.0),
        Syntax::Number => (0.78, 0.12, 60.0),
        Syntax::Function => (0.76, 0.11, 250.0),
        Syntax::Type => (0.8, 0.11, 95.0),
        Syntax::Property => (0.76, 0.1, 200.0),
    };
    rune::oklch(lightness, chroma, hue)
}

pub(super) fn small_rendered(rendered: &Rendered, p: &Palette) -> El {
    styled(rendered, SMALL, p.text, None, Emojis::default(), p)
}

pub(super) fn embed_text(rendered: &Rendered, font: TextStyle, p: &Palette) -> El {
    styled(rendered, font, p.text, None, Emojis::default(), p)
}

fn embed_card(embed: &EmbedItem, images: &Images, p: &Palette) -> El {
    if embed.media_only
        && let Some(preview) = embed.thumbnail.as_ref().or(embed.image.as_ref())
    {
        return media(preview, images, 1.0, p);
    }
    let accent = embed
        .color
        .and_then(super::discord_color)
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
    ] {
        if let Some(line) = line {
            card = card.child(text(line.as_str()).font(font).color(color).wrap());
        }
    }
    if let Some(title) = &embed.title {
        let mut heading = rich(title.clone(), Vec::new())
            .font(NAME)
            .color(p.link)
            .wrap();
        if let Some(url) = &embed.url {
            heading = heading
                .link(Link::new(0..title.len(), url.clone()))
                .on_link(|_s: &mut State, url: &str, tx: &mut Tx| {
                    if let Err(error) = tx.open_url(url) {
                        tracing::warn!(%error, "could not open the link");
                    }
                });
        }
        card = card.child(heading);
    }
    if let Some(description) = &embed.description {
        card = card.child(styled(
            description,
            SMALL,
            p.text,
            None,
            Emojis::default(),
            p,
        ));
    }
    for (name, value) in &embed.fields {
        card = card.child(
            col()
                .pt(4.0)
                .gap(2.0)
                .child(text(name.as_str()).font(LABEL).color(p.text).wrap())
                .child(styled(value, SMALL, p.text, None, Emojis::default(), p)),
        );
    }
    if let Some(image) = &embed.image {
        card = card.child(media(image, images, 1.0, p).mt(8.0));
    }
    if let Some(footer) = &embed.footer {
        card = card.child(text(footer.as_str()).font(SMALL).color(p.faint).wrap());
    }
    match &embed.thumbnail {
        Some(thumbnail) if embed.image.is_none() => {
            let scale =
                80.0 / super::message::preview_size(thumbnail.width.max(thumbnail.height)).max(1.0);
            row()
                .max_w(520.0)
                .gap(12.0)
                .child(card.grow(1.0).shrink().min_w(0.0))
                .child(media(thumbnail, images, scale.min(1.0), p))
        }
        Some(_) | None => card,
    }
}
