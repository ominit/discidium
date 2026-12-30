mod accounts;
mod artwork;
mod broadcast;
mod call;
mod channel_header;
mod chat;
mod components;
mod composer;
mod confirm;
mod context;
mod controls;
mod devices;
mod emoji;
mod field_menu;
mod form;
mod forum;
mod friends;
mod group;
mod group_settings;
mod join;
mod lightbox;
mod locked;
mod login;
mod members;
mod message;
mod message_menu;
mod message_text;
mod note;
mod pieces;
mod pins;
mod poll;
mod private_call;
mod profile;
pub mod rail;
mod recorder;
mod search;
mod servers;
mod settings;
#[cfg(all(windows, feature = "self-update"))]
pub mod setup;
mod sidebar;
mod sound;
mod stage;
mod switcher;
pub mod title_bar;
mod updating;
mod voice_channel;
mod voice_panel;
mod window;

use std::sync::OnceLock;

use rune::tok::TextStyle;
use rune::{Color, Cx, El, HelpLook, col, el, oklch, row, text};

use crate::palette::{BODY, LABEL, Palette, SMALL_STRONG};
use crate::settings::SIDEBAR_WIDTH;
use crate::snapshot::{ChannelLook, Place};
use crate::state::prefetch::Destination;
use crate::state::profile::Origin;
use crate::state::{ClientScreen, Screen, State};

pub use composer::FIELD as MESSAGE_BOX;

const ROOT: &str = "client";
const ROOM_FOR_ACTIVITY: f32 = 1080.0;

fn prefetch(entry: El, destination: Destination) -> El {
    use std::time::Duration;
    let delay = match destination {
        Destination::Profile(_) => 350,
        Destination::Server(_) | Destination::Chat(_) | Destination::Friend(_) => 140,
    };
    entry
        .hover_delays(Duration::from_millis(delay), Duration::ZERO)
        .on_hover_change(move |s: &mut State, inside, tx: &mut rune::Tx| {
            s.hover_destination(destination, inside, tx);
            tx.live_only();
        })
}

pub fn palette() -> &'static Palette {
    static PALETTE: OnceLock<Palette> = OnceLock::new();
    PALETTE.get_or_init(Palette::dark)
}

fn look<S>(cx: &mut Cx<S>, p: &Palette) {
    cx.help_look(
        HelpLook::system(true)
            .fill(p.popover)
            .ink(p.heading)
            .ring(1.0, p.outline)
            .radius(8.0)
            .padding(10.0, 7.0)
            .font(SMALL_STRONG)
            .delay(0.35)
            .arrow(5.0),
    );
    cx.focus_ring(2.0, 1.0, p.link);
    cx.caption_color(p.text);
    cx.press_on_return();
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = palette();
    look(cx, p);
    s.system_hours.set(cx.system_hour_cycle());
    let body = match &s.screen {
        Screen::Starting => col()
            .w_full()
            .h_full()
            .center()
            .gap(16.0)
            .fill(p.rail)
            .child(controls::spinner(28.0, p))
            .child(text("Starting").font(BODY).color(p.muted)),
        Screen::Login(form) => login::view(
            form,
            s.can_use_password(),
            s.has_other_accounts(),
            updating::card(s, p),
            p,
        ),
        Screen::Client(client) => {
            let from = client.profile.as_ref().map(|open| &open.from);
            let mentioned = matches!(from, Some(Origin::MessageBox(_)));
            let around = profile::Around {
                short: cx
                    .layout(ROOT)
                    .is_some_and(|[_, top, _, bottom]| bottom - top < 580.0),
                members: if matches!(from, Some(Origin::MemberList(_))) {
                    cx.layout(members::PANEL)
                } else {
                    None
                },
                caret: mentioned.then(|| cx.caret(composer::FIELD)).flatten(),
            };
            screen(s, client, cx, around, p)
        }
    };
    col()
        .w_full()
        .h_full()
        .fill(p.rail)
        .on_button(|s: &mut State, button, _| {
            if button == rune::PointerButton::Back {
                s.go_back();
            } else if button == rune::PointerButton::Forward {
                s.go_forward();
            } else {
                return false;
            }
            true
        })
        .children(s.client().map(|client| controls::spot(client.spot)))
        .children((!s.is_full_screen()).then(|| title_bar::view(s, cx.chrome_insets(), p)))
        .child(col().w_full().grow(1.0).shrink().min_h(0.0).child(body))
        .children(private_call::incoming(s, p))
        .children(devices::open(s, p))
        .children(field_menu::view(s, p))
        .children(broadcast::view(
            s,
            p,
            cx.layout_size(ROOT).map_or(480.0, |[_, height]| height),
        ))
}

fn window_width(cx: &Cx<State>) -> f32 {
    cx.layout_size(ROOT)
        .map_or(f32::INFINITY, |[width, _]| width)
}

fn screen(
    s: &State,
    client: &ClientScreen,
    cx: &Cx<State>,
    around: profile::Around,
    p: &Palette,
) -> El {
    if let Some(action) = &client.snapshot.required_action {
        return locked::view(action, updating::card(s, p), p);
    }
    let width = window_width(cx);
    let root = row().key(ROOT).w_full().h_full().fill(p.rail);
    let mut root = match stage::full_screen(s, client, p) {
        Some(stage) => root.child(stage),
        None => {
            let available = width - sidebar::width(s, width) - rail::WIDTH;
            let (left, right) = result_panels(s, client, available, p);
            let threads = client
                .threads
                .as_ref()
                .filter(|list| left.is_none() || list.all);
            root.child(sidebar::view(s, client, width, left, p))
                .child(main_pane(s, client, available, right, p))
                .child(sidebar::grip(s, width, p))
                .children(threads.map(|list| sidebar::threads::view(list, &s.images, p)))
                .children(voice_panel::ping(s, cx, p))
        }
    };
    root = root
        .children(context::view(client, p))
        .children(message_menu::view(client, &s.plugins, &s.images, p))
        .children(profile::own::view(s, client, p))
        .children(composer::attach_menu(client, p))
        .children(sound::volume_menu(s, p))
        .children(profile::view(s, client, around, p))
        .children(client.managing_accounts.then(|| accounts::view(s, p)));
    if let Some(page) = client.settings {
        root = root.child(settings::view(s, client, page, p));
    }
    root = root.children(servers::view(s, client, p));
    root.children(
        client
            .switcher
            .as_ref()
            .map(|switcher| switcher::switcher_panel(switcher, s, p)),
    )
    .children(
        client
            .group
            .as_ref()
            .map(|open| group::view(open, client, &s.images, p)),
    )
    .children(
        client
            .group_edit
            .as_ref()
            .and_then(|edit| group_settings::view(edit, client, &s.images, p)),
    )
    .children(client.join.as_ref().map(|dialog| join::view(dialog, p)))
    .children(client.form.as_ref().map(|open| form::view(open, p)))
    .children(
        client
            .poll
            .as_ref()
            .map(|poll| poll::view(poll, &s.images, p)),
    )
    .children(client.emoji.as_ref().map(|panel| {
        let user = client.session.kind() == discidium_core::AccountKind::User;
        emoji::view(panel, user, &s.images, p)
    }))
    .children(
        client
            .emoji
            .as_ref()
            .and_then(|panel| emoji::tone_menu(panel, &s.images, p)),
    )
    .children(message_text::view(client, p))
    .children(confirm::view(client, &s.images, p))
    .children(
        client
            .lightbox
            .as_ref()
            .map(|open| lightbox::view(open, &client.image_view, &s.images, cx, p)),
    )
    .children(updating::view(s, p))
}

fn result_panels(
    s: &State,
    client: &ClientScreen,
    available: f32,
    p: &Palette,
) -> (Option<El>, Option<El>) {
    if client
        .snapshot
        .channel
        .as_ref()
        .is_some_and(|ch| ch.look == ChannelLook::Voice)
    {
        return (None, None);
    }
    if let Some(channel) = &client.snapshot.channel
        && members::shown(s, client, available)
    {
        let list = members::view(s, client, channel.id, p);
        return if members::narrow(available) {
            (Some(list), None)
        } else {
            (None, Some(list))
        };
    }
    let (panel, width) = if let Some(found) = client.search() {
        (search::view(found, &s.images, p), search::WIDTH)
    } else if let Some(pinned) = &client.snapshot.pins {
        (
            pins::view(pinned.as_deref(), client.online(), &s.images, p),
            pins::WIDTH,
        )
    } else {
        return (None, None);
    };
    if available < sidebar::ROOM_FOR_CHAT + width {
        (Some(panel), None)
    } else {
        (None, Some(panel))
    }
}

fn main_pane(s: &State, client: &ClientScreen, width: f32, results: Option<El>, p: &Palette) -> El {
    let pane = col()
        .key("main")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(p.chat)
        .children(chat::notices(client, p));
    let mut body = row()
        .key("main-body")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0);
    let Some(channel) = &client.snapshot.channel else {
        let room = width + f32::from(SIDEBAR_WIDTH) + rail::WIDTH;
        let has_friends = client.session.capabilities().relationships;
        body = body.child(if client.place == Place::Home && has_friends {
            friends::view(s, client, width, room >= ROOM_FOR_ACTIVITY, p)
        } else if client.place == Place::Home {
            friends::bot_home(p)
        } else {
            chat::no_channel(p)
        });
        return pane.child(body.children(results));
    };
    if channel.look == ChannelLook::Voice {
        return pane.child(voice_channel::view(s, client, channel, width, p));
    }
    body = body
        .child(chat::view(s, client, channel, p))
        .children(results);
    pane.child(channel_header::view(s, client, channel, width, p))
        .child(body)
}

fn discord_color(color: u32) -> Option<Color> {
    rune::color::hex(&format!("#{color:06x}"))
}

fn avatar_color(seed: u64) -> Color {
    let hues = [25.0, 70.0, 145.0, 200.0, 260.0, 310.0];
    let index = usize::try_from(seed % 6).unwrap_or_default();
    oklch(0.58, 0.12, hues.get(index).copied().unwrap_or(260.0))
}

fn badge(count: u32, p: &Palette) -> El {
    let label = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    row()
        .h(16.0)
        .min_w(16.0)
        .px(4.0)
        .radius(8.0)
        .center()
        .fill(p.danger)
        .role("status")
        .label(format!("{count} mentions"))
        .child(text(label).font(crate::palette::BADGE).color(Color::WHITE))
}

fn avatar(initials: &str, seed: u64, size: f32, image: Option<&rune::image::Image>) -> El {
    if let Some(image) = image {
        return el()
            .size(size, size)
            .radius(size / 2.0)
            .pixels(image.pixels());
    }
    let shown: String = initials
        .chars()
        .take(if size < 28.0 { 1 } else { 2 })
        .collect();
    el().size(size, size)
        .radius(size / 2.0)
        .fill(avatar_color(seed))
        .center()
        .child(
            text(shown)
                .font(if size >= 64.0 {
                    TextStyle::new((size * 0.36).round(), 600.0)
                } else if size < 28.0 {
                    crate::palette::BADGE
                } else {
                    LABEL
                })
                .color(Color::WHITE),
        )
}
