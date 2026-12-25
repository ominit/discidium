use rune::{El, col, icon, row, text};

use super::{Toggle, toggle};
use crate::palette::{Palette, SMALL};
use crate::settings::Landing;
use crate::snapshot::channel_look;
use crate::state::{ClientScreen, State};
use crate::view::controls::{divider, radio, section, text_button};
use crate::view::sidebar::channel_icon;

const CHOICES: [(&str, &str, Landing); 6] = [
    (
        "land-friends",
        "Friends and direct messages",
        Landing::Friends,
    ),
    (
        "land-latest",
        "Your latest direct message",
        Landing::LatestConversation,
    ),
    ("land-last", "Where you left off", Landing::LastPlace),
    (
        "land-server",
        "The last server you had open",
        Landing::LastServer,
    ),
    ("land-ask", "Ask where to go", Landing::Ask),
    ("land-chosen", "A place you choose", Landing::Chosen),
];

const MENTIONS_FIRST: Toggle = Toggle {
    key: "mentions-first",
    title: "Unread mentions first",
    detail: "Opens the newest mention or direct message you haven't read, if you have one.",
    field: |s| &mut s.mentions_first,
};

fn chosen_place(s: &State, client: &ClientScreen, p: &Palette) -> Option<Vec<El>> {
    let cache = client.session.cache();
    let place = s.settings.chosen_landings.get(&cache.me()?.id)?;
    let channel = place.channel.and_then(|channel| cache.channel(channel));
    let found = channel.map(|channel| (channel_look(channel), cache.channel_label(channel)));
    let server = place
        .guild
        .and_then(|guild| cache.guild(guild)?.name.clone());
    drop(cache);
    let Some((look, name)) = found else {
        return Some(vec![
            text("Not found")
                .font(SMALL)
                .color(p.danger_text)
                .truncate(),
        ]);
    };
    let label = match server {
        Some(server) => format!("{name} in {server}"),
        None => name,
    };
    Some(vec![
        icon(channel_icon(look), 14.0).color(p.muted),
        text(label)
            .font(SMALL)
            .color(p.muted)
            .truncate()
            .shrink()
            .min_w(0.0),
    ])
}

fn choice(
    s: &State,
    client: &ClientScreen,
    (key, name, landing): (&'static str, &str, Landing),
    p: &Palette,
) -> El {
    let chosen = s.settings.landing == landing;
    let option = radio(key, name, chosen, p);
    if landing != Landing::Chosen {
        return option.on_press(move |s: &mut State| {
            s.change_settings(|settings| settings.landing = landing);
        });
    }
    let place = chosen_place(s, client, p);
    let has_place = place.is_some();
    let option = option.on_press(move |s: &mut State| {
        if has_place {
            s.change_settings(|settings| settings.landing = landing);
        } else {
            s.choose_landing();
        }
    });
    let change = if has_place { "Change" } else { "Choose" };
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(option.grow(1.0).shrink_by(0.0).min_w(0.0))
        .children(place.into_iter().flatten())
        .child(
            text_button("land-change", change, p)
                .px(8.0)
                .on_press(State::choose_landing),
        )
}

pub(super) fn view(s: &State, client: &ClientScreen, p: &Palette) -> El {
    col()
        .w_full()
        .child(
            col()
                .w_full()
                .pt(8.0)
                .pb(8.0)
                .role("radiogroup")
                .label("When Discidium opens")
                .child(section("When Discidium opens", p))
                .children(CHOICES.map(|item| choice(s, client, item, p))),
        )
        .child(divider(p))
        .child(toggle(s, &MENTIONS_FIRST, p))
}
