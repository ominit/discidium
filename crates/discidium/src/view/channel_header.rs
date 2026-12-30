use discidium_core::model::Status;
use rune::{Cursor, El, Tx, el, icon, row, text, text_input};

use super::controls::{Face, face, icon_button};
use super::members;
use super::sidebar::channel_icon;
use crate::icons;
use crate::palette::{Palette, SMALL, TITLE};
use crate::snapshot::{ChannelLook, ChannelView};
use crate::state::{ClientScreen, Pressed, SidePanel, State};

fn title(s: &State, channel: &ChannelView, p: &Palette) -> El {
    let name = text(channel.title.as_str())
        .key("channel-title")
        .font(TITLE)
        .color(p.heading)
        .truncate()
        .help_when_truncated(channel.title.clone());
    if let Some(person) = &channel.person {
        let id = person.id;
        let image = person.avatar.as_deref().and_then(|url| s.images.get(url));
        return super::prefetch(row(), super::Destination::Profile(id))
            .key("header-person")
            .shrink()
            .min_w(0.0)
            .h(36.0)
            .px(6.0)
            .gap(10.0)
            .center_y()
            .radius(8.0)
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(channel.title.clone())
            .focusable(true)
            .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(id, Pressed::of(tx)))
            .child(face(
                &Face {
                    initials: &person.initials,
                    seed: id.get(),
                    image,
                    status: Some(person.status),
                },
                24.0,
                p.chat,
                p,
            ))
            .child(name.shrink().min_w(0.0))
            .children(person.bot.then(|| super::controls::app_tag(p)));
    }
    let mut line = row().gap(8.0).pl(8.0).center_y().shrink().min_w(0.0);
    if let Some((parent, label)) = &channel.parent {
        let parent = *parent;
        line = line
            .child(icon(&icons::HASH, 20.0).color(p.faint))
            .child(
                super::prefetch(row(), super::Destination::Chat(parent))
                    .key("header-parent")
                    .shrink()
                    .cursor(Cursor::Pointer)
                    .role("link")
                    .label(label.clone())
                    .focusable(true)
                    .hover_group()
                    .on_press(move |s: &mut State| s.select_channel(parent))
                    .child(
                        text(label.as_str())
                            .font(TITLE)
                            .color(p.muted)
                            .group_color(p.heading)
                            .truncate()
                            .help_when_truncated(label.clone()),
                    ),
            )
            .child(icon(&icons::CHEVRON_RIGHT, 14.0).color(p.faint));
    }
    line.child(icon(channel_icon(channel.look), 20.0).color(p.faint))
        .child(name)
}

pub(super) fn view(
    s: &State,
    client: &ClientScreen,
    channel: &ChannelView,
    width: f32,
    p: &Palette,
) -> El {
    let mut header = row()
        .key("chat-header")
        .w_full()
        .h(48.0)
        .pl(8.0)
        .pr(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .child(title(s, channel, p));
    if matches!(client.panel, Some(SidePanel::Members)) {
        header = header.on_layout(|s: &mut State, [_, _, width, _]| {
            if !members::narrow(width) {
                s.dismiss_narrow_members();
            }
        });
    }
    let detail = channel.topic.clone().or_else(|| {
        channel
            .person
            .as_ref()
            .filter(|person| person.status != Status::Unknown)
            .map(|person| person.username.clone())
    });
    header = match detail.filter(|_| width >= 520.0) {
        Some(detail) => header.child(el().size(1.0, 20.0).fill(p.outline)).child(
            text(detail.replace('\n', " "))
                .font(SMALL)
                .color(p.muted)
                .truncate()
                .help_when_truncated(detail)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        ),
        None => header.child(el().grow(1.0)),
    };
    header = header.children(super::private_call::header_button(s, client, channel, p));
    if channel.look == ChannelLook::Group {
        let group = channel.id;
        header = header.child(
            icon_button(
                "group-settings-button",
                "Group settings",
                &icons::SETTINGS,
                32.0,
                p,
            )
            .on_press(move |s: &mut State| s.open_group_edit(group)),
        );
    }
    header = header.child(
        icon_button("pins-button", "Pinned messages", &icons::PIN, 32.0, p)
            .on_press(|s: &mut State| s.toggle_pins()),
    );
    if client.snapshot.members.count() > 0 {
        let narrow = members::narrow(width);
        let shown = members::shown(s, client, width);
        header = header.child(
            icon_button(
                "toggle-members",
                if shown {
                    "Hide members"
                } else {
                    "Show members"
                },
                &icons::FRIENDS,
                32.0,
                p,
            )
            .checked(shown)
            .fill(if shown {
                p.selected
            } else {
                rune::Color::TRANSPARENT
            })
            .on_press(move |s: &mut State| s.set_members_visible(!shown, narrow)),
        );
    }
    if client.session.capabilities().search && channel.look != ChannelLook::Forum {
        header = header.child(
            row()
                .key("search-box")
                .h(30.0)
                .w((width - 280.0).clamp(120.0, 190.0))
                .px(10.0)
                .gap(6.0)
                .center_y()
                .radius(8.0)
                .fill(p.input)
                .child(
                    text_input(&client.search_field, SMALL)
                        .single_line()
                        .key("search")
                        .label("Search")
                        .placeholder("Search", p.faint)
                        .color(p.text)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .on_edit(|s: &mut State| s.search_field())
                        .on_submit(|s: &mut State, _tx| s.submit_search()),
                )
                .child(icon(&icons::SEARCH, 14.0).color(p.faint)),
        );
    }
    header
}
