use discidium_core::ConnectionState;
use rune::{Color, Cursor, El, ScrollSpec, col, el, row, text};

use super::{avatar, badge};
use crate::avatars::Avatars;
use crate::palette::{CHANNEL, CHANNEL_UNREAD, LABEL, NAME, Palette, SMALL};
use crate::snapshot::{ChannelItem, ChannelLook, Platform};
use crate::state::{ClientScreen, State};

pub fn view(s: &State, client: &ClientScreen, p: &Palette) -> El {
    let platform_indicators = s.platform_indicators;
    let avatars = &s.avatars;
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
        .children(
            snapshot
                .channels
                .iter()
                .map(|item| channel_row(item, platform_indicators, avatars, p)),
        );
    col()
        .key("sidebar")
        .w(240.0)
        .h_full()
        .min_h(0.0)
        .fill(p.sidebar)
        .child(header)
        .child(channels)
        .child(user_panel(s, client, p))
}

fn channel_row(
    item: &ChannelItem,
    platform_indicators: bool,
    avatars: &Avatars,
    p: &Palette,
) -> El {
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
    let color = if item.selected || item.unread {
        p.text
    } else {
        p.muted
    };
    let font = if item.unread { CHANNEL_UNREAD } else { CHANNEL };
    let leading = match item.look {
        ChannelLook::Person | ChannelLook::Group => {
            let image = item.avatar.as_deref().and_then(|url| avatars.get(url));
            let mut picture = el().size(32.0, 32.0).child(avatar(
                &crate::format::initials(&item.label),
                id.get(),
                32.0,
                image,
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
                .font(font)
                .color(color)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if platform_indicators && !item.platforms.is_empty() {
        entry = entry.child(platform_badges(&item.platforms, p));
    }
    if item.mentions > 0 {
        entry = entry.child(badge(item.mentions, p));
    }
    if item.openable {
        entry = entry
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(move |s: &mut State| s.select_channel(id));
    }
    entry
}

fn user_panel(s: &State, client: &ClientScreen, p: &Palette) -> El {
    let avatars = &s.avatars;
    let (name, initials, status, seed) = client.snapshot.me.as_ref().map_or_else(
        || ("Connecting".to_owned(), "?".to_owned(), None, 0),
        |me| (me.name.clone(), me.initials.clone(), me.status, me.id.get()),
    );
    let connection = match &client.connection {
        ConnectionState::Connecting => "Connecting...".to_owned(),
        ConnectionState::Connected => match s.games.playing() {
            Some(game) if s.games.sharing => format!("Playing {game}"),
            Some(_) | None => "Connected".to_owned(),
        },
        ConnectionState::Reconnecting { .. } => "Reconnecting...".to_owned(),
        ConnectionState::Failed { reason } => reason.clone(),
    };
    let image = client
        .snapshot
        .me
        .as_ref()
        .and_then(|me| me.avatar.as_deref())
        .and_then(|url| avatars.get(url));
    let mut picture = el()
        .size(32.0, 32.0)
        .child(avatar(&initials, seed, 32.0, image));
    if let Some(status) = status {
        picture = picture.child(
            el().size(12.0, 12.0)
                .radius(6.0)
                .border(2.0, p.rail)
                .fill(p.status(status))
                .absolute(22.0, 22.0),
        );
    }
    let game = el()
        .key("game-activity")
        .size(28.0, 28.0)
        .radius(4.0)
        .center()
        .fill(if s.games.sharing {
            Color::TRANSPARENT
        } else {
            p.danger.alpha(0.3)
        })
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("switch")
        .label("Share game activity")
        .checked(s.games.sharing)
        .focusable(true)
        .on_press(|s: &mut State| s.toggle_game_activity())
        .child(
            text("🎮")
                .font(SMALL)
                .color(if s.games.sharing { p.text } else { p.faint }),
        );
    let plugins = row()
        .key("open-plugins")
        .h(28.0)
        .px(8.0)
        .center_y()
        .radius(4.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Plugins")
        .focusable(true)
        .on_press(|s: &mut State| s.toggle_settings())
        .child(text("Plugins").font(SMALL).color(p.muted));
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
        .child(game)
        .child(plugins)
        .child(logout)
}

pub fn platform_badges(platforms: &[Platform], p: &Palette) -> El {
    let names: Vec<&str> = platforms.iter().map(|platform| platform.name()).collect();
    row()
        .gap(2.0)
        .center_y()
        .role("img")
        .label(format!("Online on {}", names.join(", ")))
        .children(
            platforms
                .iter()
                .map(|platform| text(platform.glyph()).font(SMALL).color(p.muted)),
        )
}
