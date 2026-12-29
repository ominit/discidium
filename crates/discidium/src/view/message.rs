use rune::tok::TextStyle;
use rune::{
    Color, Cursor, El, Icon, InlineImage, Link, PointerPress, Side, Span, TextHelp, Tx, col, el,
    icon, rich, row, text,
};

use discidium_core::model::MessageId;
use discidium_plugin::{Author, Message, Reaction, Slot};

use super::avatar;
use super::components::Voting;
use super::controls::{icon_button, mention, moment, open_url, platform_badges, text_button};
use super::pieces::{self, Brush, Buttons, Drawn};
use crate::clock::Moment;
use crate::icons;
use crate::images::Images;
use crate::markdown::{Block, Rendered, Style, Syntax};
use crate::palette::{
    BADGE, BODY, BODY_STRONG, CODE, LABEL, NAME, Palette, SMALL, SMALL_STRONG, TIME, TITLE,
};
use crate::plugins::Plugins;
use crate::snapshot::{
    AttachmentItem, ChannelView, Delivery, EmbedItem, LatestReply, Lightbox, MessageItem, Preview,
    ReactionItem, ReplyItem, SystemKind, ThreadItem,
};
use crate::state::listening::{Listening, Playable};
use crate::state::message_text::{Line, Page};
use crate::state::{Pressed, Spot, State};

const AVATAR: f32 = 40.0;
const GUTTER: f32 = 16.0;
pub(super) const TOOL: f32 = 30.0;
const THREAD_CARD: f32 = 620.0;
const REACTION: f32 = 30.0;
const REACTION_EMOJI: TextStyle = TextStyle::new(17.0, 400.0).lh(22.0);
const QUICK_REACTIONS: usize = 3;
const STICKER: f32 = 160.0;

pub(super) struct RowView<'a> {
    pub(super) channel: &'a ChannelView,
    pub(super) every_tool: bool,
    pub(super) pointed_tool: Option<&'static str>,
    pub(super) show_platforms: bool,
    pub(super) role_colors: bool,
    pub(super) plugins: &'a Plugins,
    pub(super) words: &'a dyn Fn(&str) -> Rendered,
    pub(super) menu_open: bool,
    pub(super) images: &'a Images,
    pub(super) highlighted: bool,
    pub(super) compact: bool,
    pub(super) sound: (Option<&'a Listening>, u16, u16),
    pub(super) media_links: bool,
    pub(super) voting: Voting<'a>,
    pub(super) revealed: bool,
    pub(super) translation: Option<Line<'a>>,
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
        SystemKind::MissedCall => &icons::HANG_UP,
        SystemKind::Edit => &icons::PENCIL,
        SystemKind::Pin => &icons::PIN,
        SystemKind::Boost => &icons::STAR,
        SystemKind::Follow => &icons::ANNOUNCEMENT,
        SystemKind::Thread => &icons::THREAD,
        SystemKind::Poll => &icons::POLL,
    }
}

fn author_name(message: &MessageItem, p: &Palette) -> El {
    let author = message.author_id;
    super::prefetch(el(), super::Destination::Profile(author))
        .key(format!("author-{}", message.id))
        .shrink()
        .min_w(0.0)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(message.author.clone())
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(author, Pressed::of(tx)))
        .child(
            text(message.author.as_str())
                .font(NAME)
                .truncate()
                .shrink()
                .min_w(0.0)
                .color(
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

fn shown_words<'a>(message: &'a MessageItem, view: &RowView<'_>) -> &'a Rendered {
    let link = message.media_link.as_ref().filter(|_| view.media_links);
    link.unwrap_or(&message.formatted)
}

fn content(message: &MessageItem, words: &Rendered, view: &RowView<'_>, p: &Palette) -> El {
    let color = match message.delivery {
        Delivery::Sent if message.system.is_some() => p.muted,
        Delivery::Sent => p.text,
        Delivery::Pending => p.faint,
        Delivery::Failed(_) => p.danger_text,
    };
    let mut formatted = words.clone();
    if let Some(at) = &message.edited {
        let start = formatted.text.len();
        formatted.text.push_str(" (edited)");
        let end = formatted.text.len();
        formatted.styles.push((start, end, Style::Subtext));
        formatted.times.push((start + 1, end, at.clone()));
    }
    let hide = (!view.revealed).then_some(message.id);
    let look = Look {
        images: Some(view.images),
        jumbo: words.only_emoji(),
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
                        .color(if attachment.url.is_empty() {
                            p.text
                        } else {
                            p.link
                        })
                        .truncate_middle(),
                )
                .child(text(attachment.size.as_str()).font(TIME).color(p.faint)),
        )
        .children((!attachment.url.is_empty()).then(|| icon(&icons::EXTERNAL, 18.0).color(p.faint)))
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
    if let Some(sound) = &attachment.sound {
        let what = Playable {
            message: id,
            index,
            url: attachment.url.clone(),
            name: attachment.name.clone(),
        };
        return super::sound::player(&what, attachment, sound, view.sound, p);
    }
    let item = match &attachment.preview {
        Some(preview) if attachment.video => media(preview, view.images, 1.0, p)
            .center()
            .child(play_badge(56.0, p)),
        Some(preview) => media(preview, view.images, 1.0, p),
        None => file_card(attachment, p),
    };
    if attachment.url.is_empty() {
        return item.key(key);
    }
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

fn reaction(
    id: MessageId,
    index: usize,
    reaction: &ReactionItem,
    cutout: Color,
    view: &RowView<'_>,
    p: &Palette,
) -> El {
    let image = reaction
        .image
        .as_deref()
        .and_then(|url| view.images.get(url));
    let extras = pieces::draw(
        view.plugins,
        &Slot::Reaction(&Reaction {
            count: reaction.count,
            people: &reaction.reactors,
        }),
    );
    row()
        .key(format!("reaction-{id}-{index}"))
        .h(REACTION)
        .pl(7.0)
        .pr(8.0)
        .gap(7.0)
        .center_y()
        .radius(8.0)
        .fill(if reaction.me { p.chip_mine } else { p.chip })
        .border(
            1.0,
            if reaction.me {
                p.accent
            } else if reaction.supers > 0 {
                p.idle
            } else {
                Color::TRANSPARENT
            },
        )
        .hover(if reaction.me {
            p.accent.alpha(0.34)
        } else {
            p.chip_hover
        })
        .press_scale(0.96)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("{} {}", reaction.label, reaction.count))
        .help(match reaction.supers {
            0 => reaction.label.clone(),
            1 => format!("{}, 1 super reaction", reaction.label),
            supers => format!("{}, {supers} super reactions", reaction.label),
        })
        .on_press(move |s: &mut State| s.toggle_reaction(id, index))
        .child(image.map_or_else(
            || {
                el().size(20.0, 20.0).center().child(
                    text(reaction.label.as_str())
                        .font(REACTION_EMOJI)
                        .color(p.text),
                )
            },
            |image| el().size(20.0, 20.0).pixels(image.pixels()),
        ))
        .child(
            text(reaction.count.to_string())
                .font(NAME)
                .color(if reaction.me { p.mention } else { p.muted }),
        )
        .children((reaction.supers > 0).then(|| icon(&icons::STAR, 13.0).color(p.idle).ml(-2.0)))
        .children(extras.paint(&Brush {
            place: format!("{id}-{index}"),
            buttons: Buttons::Inline,
            words: &|text| embed_text(&(view.words)(text), BODY, view.images, p),
            images: view.images,
            ring: cutout,
            p,
        }))
}

fn reactions(message: &MessageItem, view: &RowView<'_>, p: &Palette) -> El {
    let id = message.id;
    let cutout = |mine| match (mine, message.mentioned) {
        (true, _) => p.chip_mine,
        (false, true) => p.cutout_lit,
        (false, false) => p.cutout,
    };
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
                .map(|(index, item)| reaction(id, index, item, cutout(item.me), view, p)),
        )
        .child(
            el().key(format!("add-reaction-{id}"))
                .size(34.0, REACTION)
                .center()
                .radius(8.0)
                .fill(p.chip)
                .hover(p.chip_hover)
                .cursor(Cursor::Pointer)
                .role("button")
                .label("Add reaction")
                .help("Add reaction")
                .on_press(move |s: &mut State, tx: &mut Tx| s.react_at(id, Spot::of(tx)))
                .child(icon(&icons::EMOJI_SOLID, 20.0).color(p.muted)),
        )
}

fn thread_card(thread: &ThreadItem, images: &Images, p: &Palette) -> El {
    let id = thread.id;
    let replies = match thread.replies {
        0 => "Open thread".to_owned(),
        1 => "1 message".to_owned(),
        count => format!("{count} messages"),
    };
    let title = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(thread.name.as_str())
                .font(BODY_STRONG)
                .color(p.heading)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .child(
            row()
                .gap(2.0)
                .center_y()
                .child(text(replies).font(SMALL_STRONG).color(p.link))
                .child(icon(&icons::CHEVRON_RIGHT, 14.0).color(p.link))
                .child(el().h(1.0).fill(Color::TRANSPARENT).group_fill(p.link).pin(
                    Some(0.0),
                    None,
                    Some(0.0),
                    Some(1.0),
                )),
        );
    super::prefetch(col(), super::Destination::Chat(id))
        .key(format!("open-thread-{id}"))
        .w_full()
        .max_w(THREAD_CARD)
        .mt(10.0)
        .px(12.0)
        .py(10.0)
        .gap(4.0)
        .radius(8.0)
        .fill(p.sidebar)
        .border(1.0, p.separator)
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("Open the thread {}", thread.name))
        .on_press(move |s: &mut State| s.select_channel(id))
        .on_visible(move |s: &mut State, visible, _tx: &mut Tx| {
            s.see_thread(id, visible);
        })
        .child(title)
        .children(
            thread
                .latest
                .as_ref()
                .map(|reply| latest_reply(reply, images, p)),
        )
}

fn latest_reply(reply: &LatestReply, images: &Images, p: &Palette) -> El {
    let face = reply.avatar.as_deref().and_then(|url| images.get(url));
    row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(avatar(&reply.initials, reply.seed, 18.0, face))
        .children(reply.bot.then(|| super::controls::tag("APP", p.accent)))
        .child(
            text(reply.author.as_str()).font(SMALL_STRONG).color(
                reply
                    .color
                    .and_then(super::discord_color)
                    .unwrap_or(p.muted),
            ),
        )
        .child(
            text(reply.text.as_str())
                .font(SMALL)
                .color(p.text)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .children(
            reply
                .media
                .then(|| icon(&icons::IMAGE, 16.0).color(p.muted)),
        )
        .child(text(reply.when.as_str()).font(TIME).color(p.faint))
}

fn thread_line(message: &MessageItem, p: &Palette) -> El {
    let top = if message.reply.is_some() { 72.0 } else { 50.0 };
    el().w(GUTTER / 2.0 + AVATAR / 2.0 + 5.0)
        .corners([0.0, 0.0, 0.0, 8.0])
        .border_sides([0.0, 0.0, 2.0, 2.0], p.outline)
        .pin(
            Some(GUTTER + AVATAR / 2.0 - 1.0),
            Some(top),
            None,
            Some(21.0),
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

fn no_words(_text: &str) -> El {
    el()
}

fn brush<'a>(
    message: &MessageItem,
    buttons: Buttons,
    view: &RowView<'a>,
    p: &'a Palette,
) -> Brush<'a> {
    Brush {
        place: message.id.to_string(),
        buttons,
        words: &no_words,
        images: view.images,
        ring: p.cutout,
        p,
    }
}

pub(super) fn for_plugins(channel: &ChannelView, message: &MessageItem) -> Option<Message> {
    let plain = message.delivery == Delivery::Sent && message.system.is_none() && !message.starter;
    plain.then(|| Message {
        id: message.id,
        channel: channel.id,
        text: message.raw.clone(),
        author: Author {
            id: message.author_id,
            name: message.author.clone(),
            bot: message.bot,
        },
        own: message.own,
    })
}

fn text_pieces(
    message: &MessageItem,
    shown: Option<&Message>,
    view: &RowView<'_>,
    p: &Palette,
) -> Vec<El> {
    let extras = shown.map_or_else(Drawn::none, |shown| {
        pieces::draw(view.plugins, &Slot::MessageText(shown))
    });
    let words = shown_words(message, view);
    let own =
        (!extras.replaces() && !words.text.is_empty()).then(|| content(message, words, view, p));
    own.into_iter()
        .chain(extras.paint(&Brush {
            words: &|text| content(message, &(view.words)(text), view, p),
            ..brush(message, Buttons::Inline, view, p)
        }))
        .collect()
}

fn body(message: &MessageItem, shown: Option<&Message>, view: &RowView<'_>, p: &Palette) -> El {
    let mut body = col().grow(1.0).shrink().min_w(0.0).gap(4.0);
    if message.system.is_some() {
        return body.child(
            row()
                .gap(8.0)
                .items_start()
                .child(
                    content(message, &message.formatted, view, p)
                        .shrink()
                        .min_w(0.0),
                )
                .child(moment(&message.time, p).mt(3.0))
                .children(message.call.map(|call| {
                    super::private_call::message_action(message.id, view.channel.id, call, p)
                })),
        );
    }
    if message.header && !view.compact {
        let mut heading = row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(author_name(message, p));
        if message.bot {
            heading = heading.child(super::controls::tag("APP", p.accent));
        }
        if let Some(tag) = &message.author_tag {
            heading = heading.child(super::controls::server_tag(tag, view.images, p));
        }
        heading = heading.children(platform_badges(view.show_platforms, &message.platforms, p));
        body = body.gap(2.0).child(heading.child(moment(&message.time, p)));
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
        let mut line = row()
            .w_full()
            .gap(8.0)
            .child(author_name(message, p).max_w_frac(0.35))
            .children(
                platform_badges(view.show_platforms, &message.platforms, p)
                    .map(|badges| badges.mt(3.5)),
            );
        let words = text_pieces(message, shown, view, p);
        if !words.is_empty() {
            line = line.child(col().gap(4.0).grow(1.0).shrink().min_w(0.0).children(words));
        }
        body = body.child(line);
    } else {
        body = body.children(text_pieces(message, shown, view, p));
    }
    if let Some(line) = view.translation {
        body = body.child(super::message_text::inline(message.id, line, p));
    }
    for (name, url) in &message.stickers {
        body = body.child(sticker(message.id, name, url, view.images, p));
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
        .children(message.poll.as_ref().map(|poll| {
            super::components::poll_card(message.id, poll, &view.voting, view.images, p)
        }))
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
    if let Some(shown) = shown {
        let below = pieces::draw(view.plugins, &Slot::MessageBelow(shown));
        body = body.children(below.paint(&Brush {
            words: &|text| embed_text(&(view.words)(text), BODY, view.images, p),
            ..brush(message, Buttons::Inline, view, p)
        }));
    }
    if let Some(thread) = &message.thread {
        body = body.child(thread_card(thread, view.images, p));
    }
    if message.private {
        body = body.child(text("Only you can see this.").font(SMALL).color(p.faint));
    }
    if let Delivery::Failed(error) = &message.delivery {
        body = body.child(failure(message, error, p));
    }
    body
}

fn sticker(id: MessageId, name: &str, url: &str, images: &Images, p: &Palette) -> El {
    let frame = el().size(STICKER, STICKER).radius(8.0);
    if let Some(image) = images.get(url) {
        return frame
            .pixels(image.pixels())
            .role("img")
            .label(name.to_owned());
    }
    if let Some(control) = images.animations.get(url) {
        let url = url.to_owned();
        return frame
            .key(format!("sticker-{id}"))
            .on_visible(move |s: &mut State, visible, _tx: &mut Tx| {
                s.images.animations.play(&url, visible);
            })
            .child(
                rune::lottie(control)
                    .size(STICKER, STICKER)
                    .label(name.to_owned()),
            );
    }
    frame
        .fill(p.card)
        .center()
        .child(text(name.to_owned()).font(SMALL).color(p.muted))
}

fn clock(at: &Moment, p: &Palette) -> El {
    text(at.clock.as_str())
        .color(p.faint)
        .help(at.full.as_str())
        .help_above()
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
            .child(clock(&message.time, p).font(TIME));
    }
    if message.header {
        let author = message.author_id;
        let image = message
            .avatar
            .as_deref()
            .and_then(|url| view.images.get(url));
        return super::prefetch(el(), super::Destination::Profile(author))
            .key(format!("avatar-{}", message.id))
            .size(AVATAR, AVATAR)
            .mt(2.0)
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(author, Pressed::of(tx)))
            .child(avatar(&message.initials, author.get(), AVATAR, image));
    }
    row()
        .w(AVATAR)
        .h(21.0)
        .center()
        .child(clock(&message.time, p).font(BADGE).group_opacity(0.0, 1.0))
}

fn text_tools(bar: El, message: &MessageItem, p: &Palette) -> El {
    let id = message.id;
    let has_text = !message.raw.is_empty();
    let help = if has_text {
        "Copy raw (left click) / View raw (right click)"
    } else {
        "Copy message data (left click) / View data (right click)"
    };
    bar.children(
        (has_text && message.system.is_none() && !message.formatted.text.is_empty()).then(|| {
            tool(
                "quick-translate",
                id,
                "Translate with Google Translate (right-click for language)",
                &icons::TRANSLATE,
                p,
            )
            .on_press(move |s: &mut State| s.translate_message(id))
            .on_secondary_press(move |s: &mut State, _, _: &mut Tx| {
                s.show_message_text(id, Page::Languages)
            })
        }),
    )
    .child(
        tool("quick-raw", id, help, &icons::RAW, p)
            .on_press(move |s: &mut State, tx: &mut Tx| s.copy_raw(id, tx))
            .on_secondary_press(move |s: &mut State, _, _: &mut Tx| {
                s.show_message_text(id, Page::Source)
            }),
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
                .child(
                    match choice.image.as_deref().and_then(|url| view.images.get(url)) {
                        Some(image) => el().size(20.0, 20.0).pixels(image.pixels()),
                        None => text(choice.label.as_str()).font(TITLE),
                    },
                )
        }))
        .child(el().size(1.0, 18.0).mx(3.0).fill(p.outline));
    let bar = text_tools(bar, message, p).child(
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
    let named = |button: El, key: &'static str| {
        button
            .on_hover_change(move |s: &mut State, inside, _tx: &mut Tx| {
                s.point_at_tool(id, key, inside);
            })
            .help_open(view.pointed_tool == Some(key))
    };
    let tool = |key, label, glyph| named(tool(key, id, label, glyph, p), key);
    let (link, pinned) = (message.link.clone(), message.pinned);
    let pin_label = if pinned { "Unpin" } else { "Pin" };
    text_tools(bar, message, p)
        .child(
            tool("quick-id", "Copy message ID", &icons::ID)
                .on_press(move |_s: &mut State, tx: &mut Tx| tx.copy(id.to_string())),
        )
        .child(
            tool("quick-link", "Copy message link", &icons::LINK)
                .on_press(move |_s: &mut State, tx: &mut Tx| tx.copy(link.clone())),
        )
        .child(
            tool("quick-unread", "Mark unread", &icons::MARK_UNREAD)
                .on_press(move |s: &mut State| s.mark_unread(id)),
        )
        .children(view.channel.can_pin.then(|| {
            tool("quick-pin", pin_label, &icons::PIN)
                .on_press(move |s: &mut State| s.set_pinned(id, !pinned))
        }))
        .child(
            tool("quick-reply", "Reply", &icons::REPLY)
                .on_press(move |s: &mut State| s.reply_to(id)),
        )
        .child(
            tool("quick-react", "Add reaction", &icons::EMOJI)
                .on_press(move |s: &mut State, tx: &mut Tx| s.react_at(id, Spot::of(tx))),
        )
        .children(message.editable().then(|| {
            tool("quick-edit", "Edit", &icons::PENCIL)
                .on_press(move |s: &mut State| s.start_edit(id))
        }))
        .child(
            tool("quick-forward", "Forward", &icons::FORWARD)
                .on_press(move |s: &mut State| s.start_forward(id)),
        )
        .children(message.can_delete(view.channel).then(|| {
            named(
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
                    .on_press(move |s: &mut State| s.delete_now(id)),
                "quick-delete",
            )
        }))
}

fn tool(key: &str, id: MessageId, label: &str, glyph: &'static Icon, p: &Palette) -> El {
    icon_button(format!("{key}-{id}"), label, glyph, TOOL, p)
        .radius(6.0)
        .focusable(false)
        .help_side(rune::Side::Top)
}

fn toolbar(message: &MessageItem, shown: Option<&Message>, view: &RowView<'_>, p: &Palette) -> El {
    let height = TOOL + 6.0;
    let top = if message.reply.is_some() {
        -height
    } else {
        -height / 2.0
    };
    let mut bar = row()
        .key(format!("toolbar-{}", message.id))
        .padding(3.0)
        .gap(1.0)
        .center_y()
        .radius(9.0)
        .fill(p.popover)
        .border(1.0, p.outline)
        .shadow(3.0, 10.0, p.shadow)
        .pin(None, Some(top), Some(16.0), None);
    if !view.menu_open {
        bar = bar.group_opacity(0.0, 1.0);
    }
    let extras = shown.map_or_else(Drawn::none, |shown| {
        pieces::draw(view.plugins, &Slot::MessageTools(shown))
    });
    let bar = bar.children(extras.paint(&brush(message, Buttons::Tools, view, p)));
    if extras.replaces() {
        bar
    } else if view.every_tool {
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
    let shown = (!view.plugins.is_idle())
        .then(|| for_plugins(view.channel, message))
        .flatten();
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
        .hover(p.hover.alpha(0.03));
    if !message.starter {
        line = line
            .on_hover_change(move |s: &mut State, inside, tx: &mut Tx| {
                s.hover_message(id, inside, tx);
            })
            .on_secondary_press(move |s: &mut State, press: PointerPress, _tx: &mut Tx| {
                s.open_message_menu(id, Spot::from(press));
            });
    }
    if message.mentioned || view.highlighted {
        line = line.child(
            el().w(2.0)
                .fill(if view.highlighted { p.accent } else { p.idle })
                .pin(Some(0.0), Some(0.0), None, Some(0.0)),
        );
    }
    if message.thread.is_some() && !view.compact {
        line = line.child(thread_line(message, p));
    }
    if let Some(reply) = &message.reply {
        line = line.child(reply_line(message, reply, view, p));
    }
    line = line.child(
        row()
            .w_full()
            .gap(GUTTER)
            .child(gutter(message, view, p))
            .child(body(message, shown.as_ref(), view, p)),
    );
    if message.delivery == Delivery::Sent && !message.starter {
        line = line.child(toolbar(message, shown.as_ref(), view, p));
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
    entry.child(line.key("message-line"))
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
                Style::Time => Span {
                    bg: Some(p.selected),
                    bg_pad: 2.0,
                    ..span
                },
                Style::Mention(_) | Style::PersonMention(_) => Span {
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
                Style::Syntax(kind) => Span {
                    color: Some(syntax_color(kind)),
                    ..span
                },
            }
        })
        .collect();
    let mut element =
        rich(rendered.text.clone(), spans)
            .font(if look.jumbo { JUMBO } else { font })
            .color(color)
            .wrap_anywhere()
            .text_helps(rendered.times.iter().map(|(start, end, full)| {
                TextHelp::new(*start..*end, full.as_str()).side(Side::Top)
            }));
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
    let mut linked = !rendered.people.is_empty() || !rendered.channels.is_empty();
    if let Some(message) = hide_spoilers {
        for &(start, end, _) in rendered
            .styles
            .iter()
            .filter(|(_, _, style)| *style == Style::Spoiler)
        {
            element = element.link(Link::new(start..end, format!("spoiler:{message}")));
            linked = true;
        }
    }
    for person in &rendered.people {
        element = element.link(Link::new(
            person.start..person.end,
            format!("person:{}", person.id),
        ));
    }
    for (start, end, channel) in &rendered.channels {
        element = element.link(Link::new(*start..*end, format!("channel:{channel}")));
    }
    for &(start, end, style) in &rendered.styles {
        if matches!(style, Style::Mention(_) | Style::PersonMention(_)) {
            let person = rendered.people.iter().find(|person| person.start == start);
            let face = person.and_then(|person| look.images?.face(person.avatar.as_deref()?));
            element = mention(element, start..end, style, face, look.role_colors, p);
        }
        if style == Style::Strike {
            element = element.strike(start, end, None);
        }
        if style == Style::Link
            && let Some(url) = rendered.link_target(start, end)
        {
            element = element.link(Link::new(start..end, url));
            linked = true;
        }
    }
    if linked {
        element = element.on_link(|s: &mut State, url: &str, tx: &mut Tx| {
            if let Some(message) = url.strip_prefix("spoiler:").and_then(|id| id.parse().ok()) {
                s.reveal_spoilers(message);
                return;
            }
            if let Some(person) = url.strip_prefix("person:").and_then(|id| id.parse().ok()) {
                s.open_profile(person, Pressed::of(tx));
                return;
            }
            if let Some(channel) = url.strip_prefix("channel:").and_then(|id| id.parse().ok()) {
                s.open_mentioned(channel);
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
    let card = embed_card((message, index), embed, view.images, p);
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

fn play_badge(size: f32, p: &Palette) -> El {
    el().size(size, size)
        .radius(size / 2.0)
        .center()
        .fill(p.scrim)
        .child(icon(&icons::PLAY, size * 0.46).color(Color::WHITE))
}

pub(super) fn opens(face: El, key: String, picture: Option<&Lightbox>) -> El {
    let Some(picture) = picture.cloned() else {
        return face;
    };
    face.key(key)
        .cursor(Cursor::Pointer)
        .role("link")
        .label(format!("Open {}", picture.name))
        .on_press(move |s: &mut State| s.open_picture(picture.clone()))
}

fn embed_card(
    (message, index): (MessageId, usize),
    embed: &EmbedItem,
    images: &Images,
    p: &Palette,
) -> El {
    let key = format!("picture-{message}-{index}");
    let open = |face: El, badge: f32| match (&embed.url, embed.video) {
        (Some(url), true) => {
            let url = url.clone();
            face.key(key.clone())
                .center()
                .cursor(Cursor::Pointer)
                .role("link")
                .label("Open the video in the browser")
                .on_press(move |_s: &mut State, tx: &mut Tx| open_url(&url, tx))
                .child(play_badge(badge, p))
        }
        _ => opens(face, key.clone(), embed.picture.as_ref()),
    };
    if embed.media_only
        && let Some(preview) = embed.thumbnail.as_ref().or(embed.image.as_ref())
    {
        return open(media(preview, images, 1.0, p), 56.0);
    }
    let small = embed
        .thumbnail
        .as_ref()
        .filter(|_| embed.image.is_none())
        .map(|thumbnail| {
            let longest = preview_size(thumbnail.width.max(thumbnail.height)).max(1.0);
            open(media(thumbnail, images, (80.0 / longest).min(1.0), p), 28.0)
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
        card = card.child(open(media(image, images, 1.0, p), 56.0));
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
