use discidium_core::model::{GuildId, Invite};
use discidium_core::{Listing, ServerPowers};
use jiff::ZonedDateTime;
use rune::{El, Icon, Tx, col, row, text};

use super::{input, person, problem};
use crate::format::{parse_timestamp_ms, time_label};
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY_STRONG, NAME, Palette, SMALL};
use crate::state::servers::{Field, Page, ServerTab};
use crate::state::{ClientScreen, State};
use crate::view::controls::{Tone, button, divider, note, spinner};
use crate::view::window::{self, Window, tab};

struct Tab {
    tab: ServerTab,
    key: &'static str,
    label: &'static str,
    glyph: &'static Icon,
    allowed: fn(ServerPowers) -> bool,
}

const TABS: [Tab; 4] = [
    Tab {
        tab: ServerTab::Overview,
        key: "server-overview",
        label: "Overview",
        glyph: &icons::SETTINGS,
        allowed: |powers| powers.edit,
    },
    Tab {
        tab: ServerTab::Roles,
        key: "server-roles",
        label: "Roles",
        glyph: &icons::SHIELD,
        allowed: |powers| powers.roles,
    },
    Tab {
        tab: ServerTab::Invites,
        key: "server-invites",
        label: "Invites",
        glyph: &icons::LINK,
        allowed: |powers| powers.invites,
    },
    Tab {
        tab: ServerTab::Bans,
        key: "server-bans",
        label: "Bans",
        glyph: &icons::BAN,
        allowed: |powers| powers.bans,
    },
];

pub(in crate::view) fn first_tab(powers: ServerPowers) -> Option<ServerTab> {
    TABS.iter()
        .find(|tab| (tab.allowed)(powers))
        .map(|tab| tab.tab)
}

fn waiting<T>(
    listing: Option<&Listing<T>>,
    (guild, tab): (GuildId, ServerTab),
    p: &Palette,
    show: impl FnOnce(&T) -> El,
) -> El {
    match listing {
        None | Some(Listing::Loading) => col()
            .w_full()
            .padding(32.0)
            .center()
            .child(spinner(28.0, p)),
        Some(Listing::Failed(error)) => col()
            .w_full()
            .gap(12.0)
            .child(
                text(format!("Couldn't load this: {error}"))
                    .font(SMALL)
                    .color(p.danger_text)
                    .wrap(),
            )
            .child(
                row().child(
                    button("server-retry", "Try again", Tone::Secondary, p)
                        .on_press(move |s: &mut State| s.open_server(guild, tab)),
                ),
            ),
        Some(Listing::Ready(found)) => show(found),
    }
}

fn used(invite: &Invite) -> String {
    let uses = invite.uses.unwrap_or_default();
    match invite.max_uses.filter(|most| *most > 0) {
        Some(most) => format!("used {uses} of {most} times"),
        None if uses == 1 => "used once".to_owned(),
        None => format!("used {uses} times"),
    }
}

fn invite_row(invite: &Invite, client: &ClientScreen, guild: GuildId, p: &Palette) -> El {
    let cache = client.session.cache();
    let place = invite
        .channel_id
        .map_or_else(String::new, |channel| super::channel_name(&cache, channel));
    let by = invite
        .inviter
        .as_ref()
        .map(|user| format!(" by {}", super::name_in(&cache, guild, user.id)))
        .unwrap_or_default();
    drop(cache);
    let ends = invite.expires_at.as_deref().and_then(parse_timestamp_ms);
    let ends = ends.map_or_else(
        || "never expires".to_owned(),
        |at| format!("expires {}", time_label(at, &ZonedDateTime::now())),
    );
    let (code, link) = (invite.code.clone(), invite.link());
    row()
        .key(format!("invite-{code}"))
        .w_full()
        .py(10.0)
        .gap(8.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(code.clone())
                        .font(BODY_STRONG)
                        .color(p.heading)
                        .truncate(),
                )
                .child(note(&format!("{place}{by}, {}, {ends}", used(invite)), p)),
        )
        .child(
            button(format!("copy-invite-{code}"), "Copy", Tone::Secondary, p)
                .label(format!("Copy invite {code}"))
                .on_press(move |_s: &mut State, tx: &mut Tx| tx.copy(link.clone())),
        )
        .child(
            button(format!("revoke-invite-{code}"), "Revoke", Tone::Danger, p)
                .label(format!("Revoke invite {code}"))
                .on_press(move |s: &mut State| s.revoke_invite(guild, code.clone())),
        )
}

fn invites(client: &ClientScreen, guild: GuildId, p: &Palette) -> El {
    let cache = client.session.cache();
    let listing = cache.invites(guild).cloned();
    let can_invite = cache.server_powers(guild).invite;
    drop(cache);
    let list = waiting(
        listing.as_ref(),
        (guild, ServerTab::Invites),
        p,
        |invites| {
            if invites.is_empty() {
                return note("This server has no invites right now.", p);
            }
            col().w_full().children(
                invites
                    .iter()
                    .map(|invite| invite_row(invite, client, guild, p)),
            )
        },
    );
    col()
        .w_full()
        .gap(12.0)
        .children(can_invite.then(|| {
            row().child(
                button("server-new-invite", "New invite", Tone::Primary, p)
                    .on_press(move |s: &mut State| s.invite_people(guild, None)),
            )
        }))
        .child(list)
}

fn bans(client: &ClientScreen, guild: GuildId, images: &Images, p: &Palette) -> El {
    let cache = client.session.cache();
    let listing = cache.bans(guild).cloned();
    drop(cache);
    let search = &client.manage.ban_search;
    let query = search.text.trim().to_lowercase();
    waiting(listing.as_ref(), (guild, ServerTab::Bans), p, |bans| {
        if bans.people.is_empty() {
            return note("Nobody is banned.", p);
        }
        let matching = bans.people.values().filter(|ban| {
            query.is_empty()
                || ban.user.username.to_lowercase().contains(&query)
                || ban.user.display_name().to_lowercase().contains(&query)
                || ban.user.id.to_string() == query
        });
        let mut list = col()
            .w_full()
            .gap(4.0)
            .child(input(
                search,
                "ban-search",
                "Search bans",
                "Search by name or user ID",
                Field::BanSearch,
                p,
            ))
            .children(matching.map(|ban| {
                let id = ban.user.id;
                let why = ban.reason.as_deref().filter(|why| !why.is_empty());
                person(
                    &ban.user,
                    ban.user.display_name(),
                    why.unwrap_or("No reason given"),
                    images,
                    p,
                )
                .key(format!("ban-{id}"))
                .child(
                    button(format!("unban-{id}"), "Unban", Tone::Secondary, p)
                        .label(format!("Unban {}", ban.user.display_name()))
                        .on_press(move |s: &mut State| s.unban(guild, id)),
                )
            }));
        if bans.more {
            list = list.child(
                row().pt(8.0).child(
                    button("more-bans", "Load more", Tone::Secondary, p)
                        .on_press(move |s: &mut State| s.more_bans(guild)),
                ),
            );
        }
        list
    })
}

pub(super) fn title(name: &str, p: &Palette) -> El {
    text(name.to_owned())
        .font(NAME)
        .color(p.heading)
        .truncate()
        .px(10.0)
        .py(8.0)
}

pub(super) fn with_problem(content: El, client: &ClientScreen, p: &Palette) -> El {
    col()
        .w_full()
        .gap(12.0)
        .children(problem(client, p).filter(|_| client.manage.dialog.is_none()))
        .child(content)
}

pub(super) fn view(s: &State, client: &ClientScreen, page: Page, p: &Palette) -> Option<El> {
    let (guild, current) = match page {
        Page::Server(guild, current) => (guild, current),
        Page::Channel(channel, current) => {
            return super::channel::page(client, channel, current, p);
        }
    };
    let (powers, name) = {
        let cache = client.session.cache();
        (
            cache.server_powers(guild),
            cache
                .guild(guild)
                .and_then(|guild| guild.name.clone())
                .unwrap_or_default(),
        )
    };
    let navigation = window::navigation(p)
        .child(title(&name, p))
        .child(divider(p))
        .children(
            TABS.iter()
                .filter(|known| (known.allowed)(powers))
                .map(|known| {
                    let page = known.tab;
                    tab(known.key, known.label, known.glyph, page == current, p)
                        .on_press(move |s: &mut State| s.open_server(guild, page))
                }),
        );
    let content = match current {
        ServerTab::Overview => client
            .manage
            .server
            .as_ref()
            .filter(|editor| editor.guild == guild)
            .map_or_else(col, |editor| {
                super::server::overview(client, editor, &s.images, p)
            }),
        ServerTab::Roles => super::server::roles(client, guild, p),
        ServerTab::Invites => invites(client, guild, p),
        ServerTab::Bans => bans(client, guild, &s.images, p),
    };
    let heading = TABS
        .iter()
        .find(|known| known.tab == current)
        .map_or("Server settings", |known| known.label);
    Some(window::view(
        &Window {
            key: "server-settings",
            label: "Server settings",
            title: heading,
        },
        navigation,
        with_problem(content, client, p),
        None,
        p,
        |s: &mut State| s.close_page(),
    ))
}
