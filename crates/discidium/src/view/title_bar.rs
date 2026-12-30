use discidium_core::model::GuildId;
use rune::{ChromeInsets, El, Titlebar, el, icon, row, text};

use super::avatar_color;
use super::controls::icon_button;
use super::rail::guild_face;
use crate::icons;
use crate::palette::{Palette, SMALL_STRONG};
use crate::snapshot::{GuildItem, Place, RailItem};
use crate::state::{ClientScreen, Screen, State};

pub const HEIGHT: f32 = 32.0;
const BUTTON: f32 = 26.0;
const PICTURE: (f32, f32) = (16.0, 5.0);

pub const fn frame() -> Titlebar {
    Titlebar::new(HEIGHT).own_frame(true)
}

fn find(client: &ClientScreen, id: GuildId) -> Option<&GuildItem> {
    client.snapshot.rail.iter().find_map(|entry| match entry {
        RailItem::Guild(guild) => (guild.id == id).then_some(guild),
        RailItem::Folder(folder) => folder.guilds.iter().find(|guild| guild.id == id),
    })
}

fn title(s: &State, p: &Palette) -> El {
    let glyph = |glyph| icon(glyph, 14.0).color(p.muted);
    let (picture, name) = match &s.screen {
        Screen::Client(client) => match client.place {
            Place::Home => (glyph(&icons::CHAT), "Direct messages"),
            Place::Guild(id) => (
                find(client, id).map_or_else(el, |guild| {
                    let image = guild.icon.as_deref().and_then(|url| s.images.get(url));
                    let fill = avatar_color(id.get()).mix(p.rail, 0.4);
                    guild_face(guild, image, PICTURE, fill, p)
                }),
                client.snapshot.sidebar_title.as_str(),
            ),
        },
        Screen::Starting | Screen::Login(_) => (glyph(&icons::MARK), discidium_update::NAME),
    };
    row()
        .key("window-title")
        .shrink()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(picture)
        .child(
            text(name)
                .font(SMALL_STRONG)
                .color(p.text)
                .truncate()
                .help_when_truncated(name)
                .shrink()
                .min_w(0.0),
        )
}

fn inbox(s: &State, p: &Palette) -> Option<El> {
    let client = s.client()?;
    let open = client.snapshot.required_action.is_none() && client.session.capabilities().search;
    open.then(|| {
        icon_button("open-mentions", "Recent mentions", &icons::INBOX, BUTTON, p)
            .on_press(|s: &mut State| s.open_mentions())
    })
}

fn history(client: &ClientScreen, p: &Palette) -> El {
    let button = |button: El, enabled| {
        if enabled {
            button
        } else {
            button.disabled(true).opacity(0.4)
        }
    };
    row()
        .gap(4.0)
        .center_y()
        .child(button(
            icon_button("go-back", "Back", &icons::ARROW_LEFT, BUTTON, p).on_press(State::go_back),
            client.can_go_back(),
        ))
        .child(button(
            icon_button("go-forward", "Forward", &icons::ARROW_RIGHT, BUTTON, p)
                .on_press(State::go_forward),
            client.can_go_forward(),
        ))
}

pub(super) fn view(s: &State, insets: ChromeInsets, p: &Palette) -> El {
    let navigation = s.client().map(|client| history(client, p));
    let tools = row()
        .gap(6.0)
        .center_y()
        .children(super::updating::badge(s, p))
        .children(inbox(s, p));
    bar(navigation, title(s, p), Some(tools), insets)
}

pub(super) fn bar(
    leading: Option<El>,
    title: El,
    trailing: Option<El>,
    insets: ChromeInsets,
) -> El {
    let side = || row().grow(1.0).shrink_by(0.0).h_full().center_y();
    row()
        .key("title-bar")
        .w_full()
        .h(HEIGHT)
        .shrink_by(0.0)
        .center_y()
        .window_drag()
        .child(
            el().key("title-bar-grip")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .window_drag()
                .modal_exempt(true),
        )
        .child(side().child(el().w(insets.leading + 8.0)).children(leading))
        .child(title)
        .child(
            side()
                .justify_end()
                .children(trailing)
                .child(el().w(insets.trailing + 8.0)),
        )
}
