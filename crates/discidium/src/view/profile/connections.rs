use discidium_core::model::ConnectedAccount;
use rune::{Color, Cursor, El, Icon, Tx, col, el, icon, row, text};

use super::super::controls::open_url;
use crate::icons;
use crate::palette::{DETAIL_STRONG, Palette, TIME};
use crate::state::State;

macro_rules! mark {
    ($file:literal) => {{
        static MARK: Icon = Icon::svg(
            concat!("connection-", $file),
            include_str!(concat!("connections/icons/", $file, ".svg")),
        );
        &MARK
    }};
}

fn brand(service: &str) -> (&str, &'static Icon, &'static str) {
    match service {
        "github" => ("GitHub", mark!("github"), "#ffffff"),
        "spotify" => ("Spotify", &icons::SPOTIFY, "#1ed760"),
        "youtube" => ("YouTube", mark!("youtube"), "#ff4040"),
        "twitch" => ("Twitch", mark!("twitch"), "#bc91ff"),
        "steam" => ("Steam", mark!("steam"), "#ffffff"),
        "reddit" => ("Reddit", mark!("reddit"), "#ff662e"),
        "twitter" | "x" => ("X", mark!("x"), "#ffffff"),
        "tiktok" => ("TikTok", mark!("tiktok"), "#ffffff"),
        "instagram" => ("Instagram", mark!("instagram"), "#ff87bc"),
        "bluesky" => ("Bluesky", mark!("bluesky"), "#55aeff"),
        "playstation" => ("PlayStation Network", mark!("playstation"), "#ffffff"),
        "xbox" => ("Xbox", mark!("xbox"), "#91db76"),
        "riotgames" => ("Riot Games", mark!("riotgames"), "#ff5261"),
        "battlenet" => ("Battle.net", mark!("battledotnet"), "#47b9ff"),
        "facebook" => ("Facebook", mark!("facebook"), "#5ba3ff"),
        "crunchyroll" => ("Crunchyroll", mark!("crunchyroll"), "#ff954b"),
        "epicgames" => ("Epic Games", mark!("epicgames"), "#ffffff"),
        "roblox" => ("Roblox", mark!("roblox"), "#ffffff"),
        "soundcloud" => ("SoundCloud", mark!("soundcloud"), "#ff8139"),
        _ => (service, &icons::LINK, "#dcdce1"),
    }
}

fn destination(account: &ConnectedAccount) -> Option<String> {
    let name = account.name.trim_start_matches('@');
    let id = account.id.as_deref();
    let (base, handle) = match account.service.as_str() {
        "github" => ("https://github.com/", name),
        "twitch" => ("https://www.twitch.tv/", name),
        "reddit" => ("https://www.reddit.com/user/", name),
        "twitter" | "x" => ("https://x.com/i/user/", id?),
        "steam" => ("https://steamcommunity.com/profiles/", id?),
        "spotify" => ("https://open.spotify.com/user/", id?),
        "youtube" => ("https://www.youtube.com/channel/", id?),
        "roblox" => ("https://www.roblox.com/users/", id?),
        _ => return None,
    };
    if handle.is_empty()
        || !handle
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    let suffix = if account.service == "roblox" {
        "/profile"
    } else {
        ""
    };
    Some(format!("{base}{handle}{suffix}"))
}

fn account(index: usize, account: &ConnectedAccount, p: &Palette) -> El {
    let (service, logo, tint) = brand(&account.service);
    let is_verified = account.verified == Some(true);
    let verified = if is_verified { ", verified" } else { "" };
    let label = format!("{} on {service}{verified}", account.name);
    let name = row()
        .w_full()
        .gap(5.0)
        .center_y()
        .child(
            text(account.name.as_str())
                .font(DETAIL_STRONG)
                .color(p.heading)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .children(is_verified.then(|| {
            el().key(format!("connection-verified-{index}"))
                .size(14.0, 14.0)
                .radius(7.0)
                .fill(p.link)
                .center()
                .help("Verified connection")
                .child(icon(&icons::CHECK, 11.0).color(p.rail))
        }));
    let item = row()
        .key(format!("profile-connection-{index}"))
        .h(56.0)
        .w_full()
        .min_w(0.0)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .radius(8.0)
        .fill(Color::BLACK.alpha(0.16))
        .border(1.0, p.outline)
        .label(label.clone())
        .help(label)
        .child(icon(logo, 24.0).color(rune::color::hex(tint).unwrap_or(p.heading)))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(name)
                .child(text(service.to_owned()).font(TIME).color(p.text).truncate()),
        );
    let Some(url) = destination(account) else {
        return item;
    };
    item.role("link")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hover_group()
        .hover(p.hover)
        .press(p.selected)
        .child(
            icon(&icons::EXTERNAL, 16.0)
                .color(p.muted)
                .group_color(p.heading),
        )
        .on_press(move |_: &mut State, tx: &mut Tx| open_url(&url, tx))
}

pub(super) fn view(accounts: &[ConnectedAccount], p: &Palette) -> El {
    col().w_full().gap(8.0).auto_fit_columns(220.0).children(
        accounts
            .iter()
            .enumerate()
            .map(|(index, connected)| account(index, connected, p)),
    )
}

#[cfg(test)]
mod tests;
