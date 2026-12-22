use discidium_core::ConnectionState;
use discidium_core::model::{ChannelId, Status};

use rune::{Color, Cursor, El, ScrollSpec, Tx, col, el, row, text, text_input};

use super::{avatar, badge};
use crate::images::Images;
use crate::palette::{BADGE, CHANNEL, CHANNEL_UNREAD, LABEL, NAME, Palette, SMALL};
use crate::snapshot::{ChannelItem, ChannelLook, Place, Platform, VoiceUser};
use crate::state::{ClientScreen, ContextTarget, State};

pub fn view(s: &State, client: &ClientScreen, p: &Palette) -> El {
    let platform_indicators = s.platform_indicators;
    let images = &s.images;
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
    let friends = (client.place == Place::Home).then(|| {
        let selected = client.channel.is_none() && !client.settings_open;
        row()
            .key("friends-entry")
            .w_full()
            .h(42.0)
            .px(8.0)
            .gap(12.0)
            .center_y()
            .radius(4.0)
            .fill(if selected {
                p.selected
            } else {
                Color::TRANSPARENT
            })
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Friends")
            .focusable(true)
            .on_press(|s: &mut State| s.show_friends(None))
            .child(text("👥").font(CHANNEL).color(p.muted))
            .child(
                text("Friends")
                    .font(CHANNEL)
                    .color(if selected { p.text } else { p.muted }),
            )
    });
    let channels = col()
        .key("channels")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .padding(8.0)
        .gap(2.0)
        .scroll(ScrollSpec::default())
        .children(friends)
        .children(
            snapshot
                .channels
                .iter()
                .map(|item| channel_row(item, platform_indicators, images, p)),
        );
    col()
        .key("sidebar")
        .w(240.0)
        .h_full()
        .min_h(0.0)
        .fill(p.sidebar)
        .child(header)
        .child(channels)
        .children(client.status_menu.then(|| status_menu(s, p)))
        .child(user_panel(s, client, p))
}

fn channel_row(item: &ChannelItem, platform_indicators: bool, images: &Images, p: &Palette) -> El {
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
            let image = item.avatar.as_deref().and_then(|url| images.get(url));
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
        ChannelLook::Thread => text("↳").font(CHANNEL).color(p.faint),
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
        .pl(8.0
            + if item.look == ChannelLook::Thread {
                16.0
            } else {
                0.0
            })
        .pr(8.0)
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
    if item.typing && !item.selected {
        entry = entry.child(text("•••").font(SMALL).color(p.muted));
    }
    if item.mentions > 0 {
        entry = entry.child(badge(item.mentions, p));
    }
    if item.openable {
        entry = entry
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(move |s: &mut State| s.select_channel(id))
            .on_secondary_press(move |s: &mut State, _press, _tx: &mut Tx| {
                s.open_context(ContextTarget::Channel(id));
            });
    }
    if item.voice.is_empty() {
        return entry;
    }
    col()
        .key(format!("voice-{id}"))
        .w_full()
        .child(entry)
        .children(item.voice.iter().map(|user| voice_row(id, user, images, p)))
}

fn voice_row(channel: ChannelId, user: &VoiceUser, images: &Images, p: &Palette) -> El {
    let image = user.avatar.as_deref().and_then(|url| images.get(url));
    let mut line = row()
        .key(format!("voice-{channel}-{}", user.id))
        .w_full()
        .h(28.0)
        .pl(32.0)
        .pr(8.0)
        .gap(8.0)
        .center_y()
        .child(avatar(&user.initials, user.id.get(), 22.0, image))
        .child(
            text(user.name.as_str())
                .font(SMALL)
                .color(p.muted)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if user.streaming {
        line = line.child(
            row()
                .h(16.0)
                .px(4.0)
                .radius(4.0)
                .center()
                .fill(p.danger)
                .child(text("LIVE").font(BADGE).color(Color::WHITE)),
        );
    }
    if user.muted {
        line = line.child(text("🔇").font(SMALL).color(p.faint));
    }
    if user.deafened {
        line = line.child(text("🔕").font(SMALL).color(p.faint));
    }
    line
}

fn user_panel(s: &State, client: &ClientScreen, p: &Palette) -> El {
    let images = &s.images;
    let (name, initials, status, seed) = client.snapshot.me.as_ref().map_or_else(
        || ("Connecting".to_owned(), "?".to_owned(), None, 0),
        |me| (me.name.clone(), me.initials.clone(), me.status, me.id.get()),
    );
    let connection = match &client.connection {
        ConnectionState::Connecting => "Connecting...".to_owned(),
        ConnectionState::Connected => match s.games.playing() {
            Some(game) if s.games.sharing => format!("Playing {game}"),
            Some(_) | None => client
                .snapshot
                .custom_status
                .clone()
                .unwrap_or_else(|| "Connected".to_owned()),
        },
        ConnectionState::Reconnecting { .. } => "Reconnecting...".to_owned(),
        ConnectionState::Failed { reason } => reason.clone(),
    };
    let image = client
        .snapshot
        .me
        .as_ref()
        .and_then(|me| me.avatar.as_deref())
        .and_then(|url| images.get(url));
    let status = Some(client.session.presence().status).or(status);
    let mut picture = el()
        .key("status-picker")
        .size(32.0, 32.0)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Set status")
        .focusable(true)
        .on_press(|s: &mut State| s.toggle_status_menu())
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
    let mentions = el()
        .key("open-mentions")
        .size(28.0, 28.0)
        .center()
        .radius(4.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Recent mentions")
        .focusable(true)
        .on_press(|s: &mut State| s.open_mentions())
        .child(text("@").font(NAME).color(p.muted));
    let plugins = el()
        .key("open-plugins")
        .size(28.0, 28.0)
        .center()
        .radius(4.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Plugins")
        .focusable(true)
        .on_press(|s: &mut State| s.toggle_settings())
        .child(text("⚙").font(NAME).color(p.muted));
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
        .children(client.session.capabilities().search.then_some(mentions))
        .child(game)
        .child(plugins)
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

fn status_menu(s: &State, p: &Palette) -> El {
    let mut menu = col()
        .key("status-menu")
        .w_full()
        .padding(8.0)
        .gap(2.0)
        .fill(p.rail)
        .border_sides([1.0, 0.0, 0.0, 0.0], p.separator);
    if let Some(client) = s.client() {
        menu = menu.child(
            row()
                .w_full()
                .gap(6.0)
                .pb(6.0)
                .center_y()
                .child(
                    text_input(&client.status_field, SMALL)
                        .key("custom-status")
                        .placeholder("Set a custom status", p.faint)
                        .color(p.text)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .px(8.0)
                        .py(6.0)
                        .radius(4.0)
                        .fill(p.input)
                        .on_edit(|s: &mut State| s.status_field())
                        .on_submit(|s: &mut State, _tx| s.save_custom_status(false)),
                )
                .child(
                    el().key("clear-status")
                        .size(24.0, 24.0)
                        .radius(12.0)
                        .center()
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label("Clear custom status")
                        .on_press(|s: &mut State| s.save_custom_status(true))
                        .child(text("✕").font(SMALL).color(p.muted)),
                ),
        );
    }
    for (index, other) in s.other_accounts().enumerate() {
        let name = other.session.cache().me().map_or_else(
            || "Another account".to_owned(),
            |me| me.display_name().to_owned(),
        );
        menu = menu.child(
            row()
                .key(format!("account-{index}"))
                .w_full()
                .h(30.0)
                .px(8.0)
                .center_y()
                .radius(4.0)
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("button")
                .label(format!("Switch to {name}"))
                .on_press(move |s: &mut State| s.switch_account(index))
                .child(text(format!("Switch to {name}")).font(SMALL).color(p.text)),
        );
    }
    menu = menu.child(
        row()
            .key("add-account")
            .w_full()
            .h(30.0)
            .px(8.0)
            .center_y()
            .radius(4.0)
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Add an account")
            .on_press(|s: &mut State| s.add_account())
            .child(text("Add an account").font(SMALL).color(p.muted)),
    );
    if s.dnd_idle.settings().enabled {
        return menu.child(
            text("Do not disturb, idle when away is managing your status.")
                .font(SMALL)
                .color(p.muted)
                .wrap(),
        );
    }

    for status in [Status::Online, Status::Idle, Status::Dnd, Status::Invisible] {
        let label = crate::format::status_label(status);

        menu = menu.child(
            row()
                .key(format!("status-{label}"))
                .w_full()
                .h(30.0)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(4.0)
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("button")
                .label(label)
                .focusable(true)
                .on_press(move |s: &mut State| s.set_status(status))
                .child(el().size(10.0, 10.0).radius(5.0).fill(p.status(status)))
                .child(text(label).font(SMALL).color(p.text)),
        );
    }
    menu
}
