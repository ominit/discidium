use discidium_core::ConnectionState;
use rune::{Color, Cursor, El, ScrollSpec, col, el, row, text};

use super::avatar;
use crate::palette::{CHANNEL, LABEL, NAME, Palette, SMALL};
use crate::snapshot::{ChannelItem, ChannelLook};
use crate::state::{ClientScreen, State};

pub fn view(client: &ClientScreen, silent_typing: bool, p: &Palette) -> El {
    let snapshot = &client.snapshot;
    let header = row()
        .key("sidebar-header")
        .w_full()
        .h(48.0)
        .px(16.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .child(
            text(snapshot.sidebar_title.as_str())
                .font(NAME)
                .color(p.text)
                .truncate(),
        );
    let channels = col()
        .key("channels")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .padding(8.0)
        .gap(2.0)
        .scroll(ScrollSpec::default())
        .children(snapshot.channels.iter().map(|item| channel_row(item, p)));
    col()
        .key("sidebar")
        .w(240.0)
        .h_full()
        .min_h(0.0)
        .fill(p.sidebar)
        .child(header)
        .child(channels)
        .child(plugins(silent_typing, p))
        .child(user_panel(client, p))
}

fn channel_row(item: &ChannelItem, p: &Palette) -> El {
    let id = item.id;
    if item.look == ChannelLook::Category {
        return row()
            .key(format!("channel-{id}"))
            .w_full()
            .pt(16.0)
            .pb(4.0)
            .px(8.0)
            .child(
                text(item.label.to_uppercase())
                    .font(LABEL)
                    .color(p.faint)
                    .truncate(),
            );
    }
    let color = if item.selected { p.text } else { p.muted };
    let leading = match item.look {
        ChannelLook::Person | ChannelLook::Group => {
            let mut picture = el().size(32.0, 32.0).child(avatar(
                &crate::format::initials(&item.label),
                id.get(),
                32.0,
            ));
            if let Some(status) = item.status {
                picture = picture.child(
                    el().size(12.0, 12.0)
                        .radius(6.0)
                        .border(2.0, p.sidebar)
                        .fill(p.status(status))
                        .absolute(22.0, 22.0),
                );
            }
            picture
        }
        ChannelLook::Voice => text("🔊").font(SMALL).color(p.faint),
        ChannelLook::Text | ChannelLook::Category => text("#").font(CHANNEL).color(p.faint),
    };
    let mut entry = row()
        .key(format!("channel-{id}"))
        .w_full()
        .h(
            if item.look == ChannelLook::Person || item.look == ChannelLook::Group {
                42.0
            } else {
                34.0
            },
        )
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(4.0)
        .fill(if item.selected {
            p.selected
        } else {
            Color::TRANSPARENT
        })
        .role("button")
        .label(item.label.clone())
        .child(leading)
        .child(
            text(item.label.as_str())
                .font(CHANNEL)
                .color(color)
                .truncate(),
        );
    if item.openable {
        entry = entry
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(move |s: &mut State| s.select_channel(id));
    }
    entry
}

fn plugins(silent_typing: bool, p: &Palette) -> El {
    let pill = row()
        .key("silent-typing")
        .h(28.0)
        .px(10.0)
        .center_y()
        .gap(6.0)
        .radius(14.0)
        .fill(if silent_typing { p.accent } else { p.input })
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("switch")
        .label("Silent typing")
        .checked(silent_typing)
        .focusable(true)
        .on_press(|s: &mut State| s.toggle_silent_typing())
        .child(
            text(if silent_typing {
                "Silent typing on"
            } else {
                "Silent typing off"
            })
            .font(SMALL)
            .color(p.text),
        );
    row().w_full().px(8.0).py(6.0).child(pill)
}

fn user_panel(client: &ClientScreen, p: &Palette) -> El {
    let (name, initials, status, seed) = client.snapshot.me.as_ref().map_or_else(
        || ("Connecting".to_owned(), "?".to_owned(), None, 0),
        |me| (me.name.clone(), me.initials.clone(), me.status, me.id.get()),
    );
    let connection = match &client.connection {
        ConnectionState::Connecting => "Connecting...".to_owned(),
        ConnectionState::Connected => "Connected".to_owned(),
        ConnectionState::Reconnecting { .. } => "Reconnecting...".to_owned(),
        ConnectionState::Failed { reason } => reason.clone(),
    };
    let mut picture = el().size(32.0, 32.0).child(avatar(&initials, seed, 32.0));
    if let Some(status) = status {
        picture = picture.child(
            el().size(12.0, 12.0)
                .radius(6.0)
                .border(2.0, p.rail)
                .fill(p.status(status))
                .absolute(22.0, 22.0),
        );
    }
    let logout = row()
        .key("logout")
        .h(28.0)
        .px(8.0)
        .center_y()
        .radius(4.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Log out")
        .focusable(true)
        .on_press(|s: &mut State| s.logout())
        .child(text("Log out").font(SMALL).color(p.muted));
    row()
        .key("user-panel")
        .w_full()
        .h(52.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .fill(p.rail)
        .child(picture)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(text(name).font(NAME).color(p.text).truncate())
                .child(
                    text(connection)
                        .key("connection")
                        .font(SMALL)
                        .color(p.muted)
                        .truncate(),
                ),
        )
        .child(logout)
}
