use rune::tok::TextStyle;
use rune::{
    Color, Cursor, El, Icon, InlineImage, Link, PointerPress, Span, Tx, col, el, icon, rich, row,
    text,
};

use discidium_core::model::MessageId;

use super::avatar;
use super::controls::{icon_button, open_url, text_button};
use crate::icons;
use crate::images::Images;
use crate::markdown::{Block, Rendered, Style, Syntax};
use crate::palette::{BADGE, BODY, CODE, LABEL, NAME, Palette, SMALL, SMALL_STRONG, TIME, TITLE};
use crate::snapshot::{
    AttachmentItem, ChannelView, Delivery, EmbedItem, MessageItem, Preview, ReactionItem, Reactor,
    ReplyItem, SystemKind,
};
use crate::state::{Spot, State};

const AVATAR: f32 = 40.0;
const GUTTER: f32 = 16.0;
const TOOL: f32 = 30.0;
const QUICK_REACTIONS: usize = 3;

pub(super) struct RowView<'a> {
    pub(super) channel: &'a ChannelView,
    pub(super) every_tool: bool,
    pub(super) show_platforms: bool,
    pub(super) role_colors: bool,
    pub(super) show_reactors: bool,
    pub(super) menu_open: bool,
    pub(super) images: &'a Images,
    pub(super) highlighted: bool,
    pub(super) compact: bool,
    pub(super) revealed: bool,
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
        .pl(GUTTER + AVATAR + GUTTER)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .child(text(label).font(SMALL).color(p.faint))
        .child(
            text_button(format!("show-blocked-{}", message.id), "Show", p)
                .on_press(|s: &mut State| s.show_blocked()),
        )
}

const fn system_icon(kind: SystemKind) -> &'static Icon {
    match kind {
        SystemKind::Arrive => &icons::ARROW_RIGHT,
        SystemKind::Leave => &icons::LOG_OUT,
        SystemKind::Call => &icons::PHONE,
        SystemKind::Edit => &icons::PENCIL,
        SystemKind::Pin => &icons::PIN,
        SystemKind::Boost => &icons::STAR,
        SystemKind::Follow => &icons::ANNOUNCEMENT,
        SystemKind::Thread => &icons::THREAD,
    }
}

fn author_name(message: &MessageItem, p: &Palette) -> El {
    let author = message.author_id;
    el().key(format!("author-{}", message.id))
        .cursor(Cursor::Pointer)
        .role("button")
        .label(message.author.clone())
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(author, Spot::of(tx)))
        .child(
            text(message.author.as_str()).font(NAME).color(
                message
                    .author_color
                    .and_then(super::discord_color)
                    .unwrap_or(p.heading),
            ),
        )
}

fn reply_line(message: &MessageItem, reply: &ReplyItem, view: &RowView<'_>, p: &Palette) -> El {
    let mut line = row()
        .key(format!("reply-to-{}", message.id))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(6.0)
        .center_y();
    match &reply.author {
        Some(author) => {
            let image = reply.avatar.as_deref().and_then(|url| view.images.get(url));
            line = line
                .child(avatar(&reply.initials, reply.seed, 16.0, image))
                .child(
                    text(author.as_str())
                        .font(SMALL_STRONG)
                        .color(reply.color.and_then(super::discord_color).unwrap_or(p.text)),
                );
        }
        None => line = line.child(icon(&icons::REPLY, 14.0).color(p.faint)),
    }
    let mut preview = text(reply.text.as_str())
        .font(SMALL)
        .color(p.muted)
        .truncate()
        .shrink()
        .min_w(0.0);
    if let Some(target) = message.reply_to {
        preview = preview.group_color(p.heading);
        line = line
            .hover_group()
            .cursor(Cursor::Pointer)
            .role("link")
            .label("Jump to the message this replies to")
            .on_press(move |s: &mut State| s.jump_to(target));
    }
    row()
        .w_full()
        .h(22.0)
        .gap(GUTTER / 2.0)
        .items_start()
        .child(
            el().w(AVATAR + GUTTER / 2.0).h_full().child(
                el().size(AVATAR / 2.0 + 6.0, 11.0)
                    .corners([6.0, 0.0, 0.0, 0.0])
                    .border_sides([2.0, 0.0, 0.0, 2.0], p.outline)
                    .absolute(AVATAR / 2.0 - 1.0, 9.0),
            ),
        )
        .child(line.child(preview))
}

fn content(message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    let color = match message.delivery {
        Delivery::Sent if message.system.is_some() => p.muted,
        Delivery::Sent => p.text,
        Delivery::Pending => p.faint,
        Delivery::Failed(_) => p.danger_text,
    };
    let mut formatted = message.formatted.clone();
    if message.edited {
        let start = formatted.text.len();
        formatted.text.push_str(" (edited)");
        formatted
            .styles
            .push((start, formatted.text.len(), Style::Subtext));
    }
    let hide = (!view.revealed).then_some(message.id);
    let look = Look {
        images: Some(view.images),
        jumbo: message.formatted.only_emoji(),
        message: Some(message.id),
        role_colors: view.role_colors,
    };
    styled(&formatted, BODY, color, hide, look, p)
}

fn file_card(attachment: &AttachmentItem, p: &Palette) -> El {
    row()
        .w_full()
        .max_w(420.0)
        .padding(12.0)
        .gap(12.0)
        .center_y()
        .radius(10.0)
        .fill(p.card)
        .border(1.0, p.separator)
        .child(icon(&icons::FILE, 28.0).color(p.muted))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(attachment.name.as_str())
                        .font(BODY)
                        .color(p.link)
                        .truncate_middle(),
                )
                .child(text(attachment.size.as_str()).font(TIME).color(p.faint)),
        )
        .child(icon(&icons::EXTERNAL, 18.0).color(p.faint))
}

fn attachment(
    message: &MessageItem,
    index: usize,
    attachment: &AttachmentItem,
    view: &RowView<'_>,
    p: &Palette,
) -> El {
    let id = message.id;
    let key = format!("file-{id}-{index}");
    if attachment.spoiler && !view.revealed {
        let (width, height) = attachment
            .preview
            .as_ref()
            .map_or((220.0, 64.0), |preview| {
                (preview_size(preview.width), preview_size(preview.height))
            });
        return el()
            .key(key)
            .size(width, height)
            .radius(10.0)
            .fill(p.card)
            .center()
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Show spoiler")
            .on_press(move |s: &mut State| s.reveal_spoilers(id))
            .child(
                row()
                    .h(28.0)
                    .px(12.0)
                    .center()
                    .radius(14.0)
                    .fill(p.scrim)
                    .child(text("Spoiler").font(LABEL).color(Color::WHITE)),
            );
    }
    let item = match &attachment.preview {
        Some(preview) => media(preview, view.images, 1.0, p),
        None => file_card(attachment, p),
    };
    let url = attachment.url.clone();
    let viewable = attachment.full.is_some();
    item.key(key)
        .cursor(Cursor::Pointer)
        .role("link")
        .label(format!("Open {}", attachment.name))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if viewable {
                s.open_lightbox(id, index);
            } else {
                open_url(&url, tx);
            }
        })
}

fn reactor(message: MessageId, index: usize, person: &Reactor, images: &Images, p: &Palette) -> El {
    let id = person.id;
    let image = person.avatar.as_deref().and_then(|url| images.get(url));
    el().key(format!("reactor-{message}-{index}-{id}"))
        .size(20.0, 20.0)
        .center()
        .radius(10.0)
        .fill(p.card)
        .ml(-6.0)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(person.name.clone())
        .help(person.name.clone())
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(id, Spot::of(tx)))
        .child(avatar(&person.initials, id.get(), 18.0, image))
}

fn reactors(
    message: MessageId,
    index: usize,
    reaction: &ReactionItem,
    images: &Images,
    p: &Palette,
) -> El {
    let shown = u32::try_from(reaction.reactors.len()).unwrap_or(u32::MAX);
    let more = reaction.count.saturating_sub(shown);
    row()
        .pl(6.0)
        .center_y()
        .children(
            reaction
                .reactors
                .iter()
                .map(|person| reactor(message, index, person, images, p)),
        )
        .children((more > 0).then(|| text(format!("+{more}")).font(LABEL).color(p.faint).ml(4.0)))
}

fn reaction(
    id: MessageId,
    index: usize,
    reaction: &ReactionItem,
    show_reactors: bool,
    images: &Images,
    p: &Palette,
) -> El {
    let image = reaction.image.as_deref().and_then(|url| images.get(url));
    row()
        .key(format!("reaction-{id}-{index}"))
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .fill(if reaction.me {
            p.accent.alpha(0.22)
        } else {
            p.card
        })
        .border(1.0, if reaction.me { p.accent } else { p.separator })
        .hover(p.hover)
        .press_scale(0.96)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("{} {}", reaction.label, reaction.count))
        .help(reaction.label.clone())
        .on_press(move |s: &mut State| s.toggle_reaction(id, index))
        .child(image.map_or_else(
            || text(reaction.label.as_str()).font(BODY).color(p.text),
            |image| el().size(18.0, 18.0).pixels(image.pixels()),
        ))
        .child(
            text(reaction.count.to_string())
                .font(LABEL)
                .color(if reaction.me { p.heading } else { p.muted }),
        )
        .children(
            (show_reactors && !reaction.reactors.is_empty())
                .then(|| reactors(id, index, reaction, images, p)),
        )
}

fn reactions(message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    let id = message.id;
    row()
        .key(format!("reactions-{id}"))
        .on_visible(move |s: &mut State, visible, _tx: &mut Tx| s.see_reactions(id, visible))
        .pt(4.0)
        .gap(4.0)
        .flex_wrap()
        .children(
            message
                .reactions
                .iter()
                .enumerate()
                .map(|(index, item)| reaction(id, index, item, view.show_reactors, view.images, p)),
        )
        .child(
            icon_button(
                format!("add-reaction-{id}"),
                "Add reaction",
                &icons::EMOJI,
                28.0,
                p,
            )
            .group_opacity(0.0, 1.0)
            .on_press(move |s: &mut State, tx: &mut Tx| s.react_at(id, Spot::of(tx))),
        )
}

fn failure(message: &MessageItem, error: &str, p: &Palette) -> El {
    let id = message.id;
    row()
        .gap(12.0)
        .center_y()
        .flex_wrap()
        .child(
            text(format!("Not sent: {error}"))
                .font(SMALL)
                .color(p.danger_text)
                .wrap_anywhere(),
        )
        .child(
            text_button(format!("retry-{id}"), "Try again", p)
                .on_press(move |s: &mut State| s.retry(id)),
        )
        .child(
            text_button(format!("discard-{id}"), "Delete", p)
                .on_press(move |s: &mut State| s.discard(id)),
        )
}

fn body(message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    let mut body = col().grow(1.0).shrink().min_w(0.0).gap(4.0);
    if message.system.is_some() {
        return body.child(
            row()
                .gap(8.0)
                .items_start()
                .child(content(message, view, p).shrink().min_w(0.0))
                .child(
                    text(message.time.as_str())
                        .font(TIME)
                        .color(p.faint)
                        .mt(3.0),
                ),
        );
    }
    if message.header && !view.compact {
        let mut heading = row().gap(8.0).center_y().child(author_name(message, p));
        if message.bot {
            heading = heading.child(super::controls::tag("APP", p.accent));
        }
        if let Some(tag) = &message.author_tag {
            heading = heading.child(super::controls::server_tag(tag, view.images, p));
        }
        if view.show_platforms && !message.platforms.is_empty() {
            heading = heading.child(super::sidebar::platform_badges(&message.platforms, p));
        }
        body = body
            .gap(2.0)
            .child(heading.child(text(message.time.as_str()).font(TIME).color(p.faint)));
    }
    if message.forwarded {
        body = body.child(
            row()
                .gap(6.0)
                .center_y()
                .child(icon(&icons::FORWARD, 14.0).color(p.faint))
                .child(text("Forwarded").font(SMALL).color(p.faint)),
        );
    }
    if view.compact {
        let mut line = row().gap(8.0).child(author_name(message, p));
        if !message.formatted.text.is_empty() {
            line = line.child(content(message, view, p).grow(1.0).shrink().min_w(0.0));
        }
        body = body.child(line);
    } else if !message.formatted.text.is_empty() {
        body = body.child(content(message, view, p));
    }
    for (name, url) in &message.stickers {
        let frame = el().size(160.0, 160.0).radius(8.0);
        body = body.child(match view.images.get(url) {
            Some(image) => frame.pixels(image.pixels()).role("img").label(name.clone()),
            None => frame
                .fill(p.card)
                .center()
                .child(text(name.as_str()).font(SMALL).color(p.muted)),
        });
    }
    body = body
        .children(
            message
                .embeds
                .iter()
                .enumerate()
                .map(|(index, embed)| gif_card(message.id, index, embed, view, p)),
        )
        .children(
            message
                .components
                .iter()
                .map(|item| super::components::component(message.id, item, view.images, p)),
        )
        .children(
            message
                .poll
                .as_ref()
                .map(|poll| super::components::poll_card(message.id, poll, p)),
        )
        .children(
            message
                .attachments
                .iter()
                .enumerate()
                .map(|(index, item)| attachment(message, index, item, view, p)),
        );
    if !message.reactions.is_empty() {
        body = body.child(reactions(message, view, p));
    }
    if message.private {
        body = body.child(text("Only you can see this.").font(SMALL).color(p.faint));
    }
    if let Delivery::Failed(error) = &message.delivery {
        body = body.child(failure(message, error, p));
    }
    body
}

fn gutter(message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    if let Some(kind) = message.system {
        return el()
            .size(AVATAR, 21.0)
            .center()
            .child(icon(system_icon(kind), 16.0).color(p.faint));
    }
    if view.compact {
        return el()
            .w(AVATAR)
            .pt(3.0)
            .child(text(message.clock.as_str()).font(TIME).color(p.faint));
    }
    if message.header {
        let author = message.author_id;
        let image = message
            .avatar
            .as_deref()
            .and_then(|url| view.images.get(url));
        return el()
            .key(format!("avatar-{}", message.id))
            .size(AVATAR, AVATAR)
            .mt(2.0)
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(author, Spot::of(tx)))
            .child(avatar(&message.initials, author.get(), AVATAR, image));
    }
    row().w(AVATAR).h(21.0).center().child(
        text(message.clock.as_str())
            .font(BADGE)
            .color(p.faint)
            .group_opacity(0.0, 1.0),
    )
}

fn quick_tools(bar: El, message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    let id = message.id;
    let reactions = view.channel.reaction_choices.iter().take(QUICK_REACTIONS);
    let bar = bar
        .children(reactions.enumerate().map(|(index, choice)| {
            el().key(format!("tap-{id}-{index}"))
                .size(TOOL, TOOL)
                .radius(6.0)
                .center()
                .hover(p.hover)
                .press(p.selected)
                .cursor(Cursor::Pointer)
                .role("button")
                .label(format!("React with {}", choice.label))
                .on_press(move |s: &mut State| s.react(id, index))
                .child(text(choice.label.as_str()).font(TITLE))
        }))
        .child(el().size(1.0, 18.0).mx(3.0).fill(p.outline))
        .child(
            tool("quick-react", id, "Add reaction", &icons::EMOJI, p)
                .on_press(move |s: &mut State, tx: &mut Tx| s.react_at(id, Spot::of(tx))),
        );
    let bar = if message.editable() {
        bar.child(
            tool("quick-edit", id, "Edit", &icons::PENCIL, p)
                .on_press(move |s: &mut State| s.start_edit(id)),
        )
    } else {
        bar.child(
            tool("quick-reply", id, "Reply", &icons::REPLY, p)
                .on_press(move |s: &mut State| s.reply_to(id)),
        )
    };
    bar.child(
        tool("quick-forward", id, "Forward", &icons::FORWARD, p)
            .on_press(move |s: &mut State| s.start_forward(id)),
    )
    .child(
        tool("more", id, "More", &icons::MORE, p).on_press(move |s: &mut State, tx: &mut Tx| {
            s.open_message_menu(id, Spot::of(tx));
        }),
    )
}

fn every_tool(bar: El, message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    let id = message.id;
    let (link, pinned) = (message.link.clone(), message.pinned);
    let pin_label = if pinned { "Unpin" } else { "Pin" };
    bar.child(
        tool("quick-id", id, "Copy message ID", &icons::ID, p)
            .on_press(move |_s: &mut State, tx: &mut Tx| tx.copy(id.to_string())),
    )
    .child(
        tool("quick-link", id, "Copy message link", &icons::LINK, p)
            .on_press(move |_s: &mut State, tx: &mut Tx| tx.copy(link.clone())),
    )
    .child(
        tool("quick-unread", id, "Mark unread", &icons::MARK_UNREAD, p)
            .on_press(move |s: &mut State| s.mark_unread(id)),
    )
    .children(view.channel.can_pin.then(|| {
        tool("quick-pin", id, pin_label, &icons::PIN, p)
            .on_press(move |s: &mut State| s.set_pinned(id, !pinned))
    }))
    .child(
        tool("quick-reply", id, "Reply", &icons::REPLY, p)
            .on_press(move |s: &mut State| s.reply_to(id)),
    )
    .child(
        tool("quick-react", id, "Add reaction", &icons::EMOJI, p)
            .on_press(move |s: &mut State, tx: &mut Tx| s.react_at(id, Spot::of(tx))),
    )
    .children(message.editable().then(|| {
        tool("quick-edit", id, "Edit", &icons::PENCIL, p)
            .on_press(move |s: &mut State| s.start_edit(id))
    }))
    .child(
        tool("quick-forward", id, "Forward", &icons::FORWARD, p)
            .on_press(move |s: &mut State| s.start_forward(id)),
    )
    .children(message.can_delete(view.channel).then(|| {
        el().key(format!("quick-delete-{id}"))
            .size(TOOL, TOOL)
            .radius(6.0)
            .center()
            .hover(p.danger.alpha(0.2))
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Delete right away")
            .help("Delete right away")
            .help_side(rune::Side::Top)
            .child(icon(&icons::TRASH, 19.0).color(p.danger_text))
            .on_press(move |s: &mut State| s.delete_now(id))
    }))
}

fn tool(key: &str, id: MessageId, label: &str, glyph: &'static Icon, p: &Palette) -> El {
    icon_button(format!("{key}-{id}"), label, glyph, TOOL, p)
        .radius(6.0)
        .focusable(false)
        .help_side(rune::Side::Top)
}

fn toolbar(message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    let mut bar = row()
        .key(format!("toolbar-{}", message.id))
        .padding(3.0)
        .gap(1.0)
        .center_y()
        .radius(9.0)
        .fill(p.popover)
        .border(1.0, p.outline)
        .shadow(3.0, 10.0, p.shadow)
        .pin(None, Some(-18.0), Some(16.0), None);
    if !view.menu_open {
        bar = bar.group_opacity(0.0, 1.0);
    }
    if view.every_tool {
        every_tool(bar, message, view, p)
    } else {
        quick_tools(bar, message, view, p)
    }
}

pub(super) fn message_row(message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    if message.blocked > 0 {
        return separated(message, blocked_row(message, p), p);
    }
    let id = message.id;
    let mut line = col()
        .w_full()
        .px(GUTTER)
        .py(2.0)
        .mt(if message.header && !view.compact {
            14.0
        } else {
            0.0
        })
        .hover_group()
        .fill(if view.highlighted {
            p.accent.alpha(0.16)
        } else if view.menu_open {
            p.hover
        } else if message.mentioned {
            p.idle.alpha(0.08)
        } else {
            Color::TRANSPARENT
        })
        .hover(p.hover.alpha(0.03))
        .on_hover_change(move |s: &mut State, inside, tx: &mut Tx| s.hover_message(id, inside, tx))
        .on_secondary_press(move |s: &mut State, press: PointerPress, _tx: &mut Tx| {
            s.open_message_menu(id, Spot::from(press));
        });
    if message.mentioned || view.highlighted {
        line = line.child(
            el().w(2.0)
                .fill(if view.highlighted { p.accent } else { p.idle })
                .pin(Some(0.0), Some(0.0), None, Some(0.0)),
        );
    }
    if let Some(reply) = &message.reply {
        line = line.child(reply_line(message, reply, view, p));
    }
    line = line.child(
        row()
            .w_full()
            .gap(GUTTER)
            .child(gutter(message, view, p))
            .child(body(message, view, p)),
    );
    if message.delivery == Delivery::Sent {
        line = line.child(toolbar(message, view, p));
    }
    separated(message, line, p)
}

fn separated(message: &MessageItem, line: El, p: &Palette) -> El {
    let mut entry = col().key(message.key.as_str()).w_full();
    let new_tag = || {
        row()
            .h(16.0)
            .px(6.0)
            .radius(4.0)
            .center()
            .fill(p.danger)
            .child(text("New").font(BADGE).color(Color::WHITE))
    };
    let rule = |color: Color| el().h(1.0).grow(1.0).fill(color);
    match (&message.day, message.new_divider) {
        (Some(day), new) => {
            let color = if new { p.danger } else { p.separator };
            let mut divider = row()
                .w_full()
                .px(16.0)
                .pt(22.0)
                .gap(8.0)
                .center_y()
                .child(rule(color))
                .child(text(day.as_str()).font(LABEL).color(if new {
                    p.danger_text
                } else {
                    p.faint
                }))
                .child(rule(color));
            if new {
                divider = divider.key(format!("new-{}", message.id)).child(new_tag());
            }
            entry = entry.child(divider);
        }
        (None, true) => {
            entry = entry.child(
                row()
                    .key(format!("new-{}", message.id))
                    .w_full()
                    .px(16.0)
                    .pt(12.0)
                    .gap(4.0)
                    .center_y()
                    .child(rule(p.danger))
                    .child(new_tag()),
            );
        }
        (None, false) => {}
    }
    entry.child(line)
}

#[derive(Clone, Copy, Default)]
struct Look<'a> {
    images: Option<&'a Images>,
    jumbo: bool,
    message: Option<MessageId>,
    role_colors: bool,
}

fn code_card(body: &Rendered, index: usize, look: Look<'_>, p: &Palette) -> El {
    let code = inline(body, CODE, p.text, None, look, p);
    let card = col()
        .w_full()
        .max_w(720.0)
        .px(12.0)
        .py(10.0)
        .radius(8.0)
        .fill(p.card)
        .border(1.0, p.separator)
        .child(code);
    let Some(id) = look.message else {
        return card;
    };
    let text = body.text.clone();
    card.child(
        icon_button(
            format!("copy-code-{id}-{index}"),
            "Copy code",
            &icons::COPY,
            28.0,
            p,
        )
        .fill(p.popover)
        .group_opacity(0.0, 1.0)
        .focusable(false)
        .pin(None, Some(6.0), Some(6.0), None)
        .on_press(move |_s: &mut State, tx: &mut Tx| tx.copy(text.clone())),
    )
}

const JUMBO: TextStyle = TextStyle::new(40.0, 400.0);

fn styled(
    rendered: &Rendered,
    font: TextStyle,
    color: Color,
    hide_spoilers: Option<MessageId>,
    look: Look<'_>,
    p: &Palette,
) -> El {
    if rendered.blocks.is_empty() {
        return inline(rendered, font, color, hide_spoilers, look, p);
    }
    col()
        .w_full()
        .gap(4.0)
        .children(rendered.pieces().iter().enumerate().map(|(index, piece)| {
            match piece.block {
                None => inline(&piece.body, font, color, hide_spoilers, look, p),
                Some(Block::Code) => code_card(&piece.body, index, look, p),
                Some(Block::Quote) => row()
                    .w_full()
                    .gap(12.0)
                    .child(el().w(4.0).self_stretch().radius(2.0).fill(p.outline))
                    .child(
                        inline(&piece.body, font, color, hide_spoilers, look, p)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    ),
            }
        }))
}

fn mention(span: Span, role: Option<u32>, p: &Palette) -> Span {
    let color = role.and_then(super::discord_color);
    Span {
        bg: Some(
            color
                .unwrap_or(p.accent)
                .alpha(if color.is_some() { 0.16 } else { 0.3 }),
        ),
        bg_pad: 1.0,
        color,
        weight: Some(500.0),
        ..span
    }
}

fn inline(
    rendered: &Rendered,
    font: TextStyle,
    color: Color,
    hide_spoilers: Option<MessageId>,
    look: Look<'_>,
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
                Style::Strike => span,
                Style::Code => Span {
                    mono: true,
                    bg: Some(p.selected),
                    bg_pad: 2.0,
                    ..span
                },
                Style::Spoiler => Span {
                    bg: Some(hide_spoilers.map_or(p.selected, |_| p.covered)),
                    bg_pad: 1.0,
                    color: hide_spoilers.map(|_| p.covered),
                    ..span
                },
                Style::Link => Span {
                    color: Some(p.link),
                    underline: Some(p.link),
                    ..span
                },
                Style::Mention(role) => mention(span, role, p),
                Style::PersonMention(role) => mention(span, role.filter(|_| look.role_colors), p),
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
                Style::Syntax(kind) => Span {
                    color: Some(syntax_color(kind)),
                    ..span
                },
            }
        })
        .collect();
    let mut element = rich(rendered.text.clone(), spans)
        .font(if look.jumbo { JUMBO } else { font })
        .color(color)
        .wrap_anywhere();
    let size = if look.jumbo { 48.0 } else { 22.0 };
    for (start, end, emoji) in &rendered.emojis {
        if let Some(image) = look.images.and_then(|images| images.get(&emoji.url())) {
            element = element.inline_image(
                *start..*end,
                InlineImage::new(image.pixels().clone(), size, size * 0.8, size * 0.2),
            );
        }
    }
    if look.message.is_some() {
        element = element.selectable(true);
    }
    let mut linked = false;
    for &(start, end, style) in &rendered.styles {
        if style == Style::Strike {
            element = element.strike(start, end, None);
        }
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
            if !opened {
                open_url(url, tx);
            }
        });
    }
    element
}

pub(super) fn media(preview: &Preview, images: &Images, scale: f32, p: &Palette) -> El {
    let width = super::message::preview_size(preview.width) * scale;
    let height = super::message::preview_size(preview.height) * scale;
    let frame = el().size(width, height).radius(8.0);
    match images.get(&preview.url) {
        Some(image) => frame.pixels(image.pixels()),
        None => frame.fill(p.card),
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

pub(super) fn small_rendered(rendered: &Rendered, images: &Images, p: &Palette) -> El {
    embed_text(rendered, SMALL, images, p)
}

pub(super) fn embed_text(rendered: &Rendered, font: TextStyle, images: &Images, p: &Palette) -> El {
    let look = Look {
        images: Some(images),
        ..Look::default()
    };
    styled(rendered, font, p.text, None, look, p)
}

fn embed_words(embed: &EmbedItem, images: &Images, p: &Palette) -> El {
    let mut words = col().grow(1.0).shrink().min_w(0.0).gap(4.0);
    for (line, font, color) in [
        (&embed.provider, TIME, p.muted),
        (&embed.author, SMALL_STRONG, p.text),
    ] {
        if let Some(line) = line {
            words = words.child(text(line.as_str()).font(font).color(color).wrap_anywhere());
        }
    }
    if let Some(title) = &embed.title {
        let mut heading = rich(title.clone(), Vec::new())
            .font(NAME)
            .color(if embed.url.is_some() {
                p.link
            } else {
                p.heading
            })
            .wrap_anywhere();
        if let Some(url) = &embed.url {
            heading = heading
                .link(Link::new(0..title.len(), url.clone()))
                .on_link(|_s: &mut State, url: &str, tx: &mut Tx| open_url(url, tx));
        }
        words = words.child(heading);
    }
    if let Some(description) = &embed.description {
        words = words.child(small_rendered(description, images, p));
    }
    for (name, value) in &embed.fields {
        words = words.child(
            col()
                .pt(4.0)
                .gap(2.0)
                .child(
                    text(name.as_str())
                        .font(LABEL)
                        .color(p.heading)
                        .wrap_anywhere(),
                )
                .child(small_rendered(value, images, p)),
        );
    }
    words
}

fn gif_card(
    message: MessageId,
    index: usize,
    embed: &EmbedItem,
    view: &RowView<'_>,
    p: &Palette,
) -> El {
    let card = embed_card(embed, view.images, p);
    match &embed.gif {
        Some(gif) => card.hover_group().child(super::emoji::favorite_star(
            format!("star-{message}-{index}"),
            gif.clone(),
            embed.favorite,
            p,
        )),
        None => card,
    }
}

fn embed_card(embed: &EmbedItem, images: &Images, p: &Palette) -> El {
    if embed.media_only
        && let Some(preview) = embed.thumbnail.as_ref().or(embed.image.as_ref())
    {
        return media(preview, images, 1.0, p);
    }
    let small = embed
        .thumbnail
        .as_ref()
        .filter(|_| embed.image.is_none())
        .map(|thumbnail| {
            let longest = preview_size(thumbnail.width.max(thumbnail.height)).max(1.0);
            media(thumbnail, images, (80.0 / longest).min(1.0), p)
        });
    let mut card = col()
        .max_w(520.0)
        .py(12.0)
        .pl(16.0)
        .pr(14.0)
        .gap(8.0)
        .radius(8.0)
        .fill(p.card)
        .border(1.0, p.separator)
        .clip_rounded(8.0)
        .child(
            el().w(4.0)
                .fill(
                    embed
                        .color
                        .and_then(super::discord_color)
                        .unwrap_or(p.outline),
                )
                .pin(Some(0.0), Some(0.0), None, Some(0.0)),
        )
        .child(
            row()
                .w_full()
                .gap(16.0)
                .child(embed_words(embed, images, p))
                .children(small),
        );
    if let Some(image) = &embed.image {
        card = card.child(media(image, images, 1.0, p));
    }
    if let Some(footer) = &embed.footer {
        card = card.child(
            text(footer.as_str())
                .font(TIME)
                .color(p.faint)
                .wrap_anywhere(),
        );
    }
    card
}
