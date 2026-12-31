use discidium_core::http::MemberChange;
use discidium_core::model::{GuildId, UserId};
use rune::{Cursor, El, ScrollSpec, Side, col, el, icon, row, text};

use super::{card, choices, footer, framed, heading, input, labeled, name_in, problem};
use crate::icons;
use crate::palette::{BODY, Palette, SMALL};
use crate::snapshot::Place;
use crate::state::servers::{Field, MemberDialog, MemberTask};
use crate::state::{ClientScreen, Spot, State};
use crate::view::controls::{Tone, at_spot, button, checkbox, menu_divider, menu_item, note};
use crate::view::discord_color;

const DELETE: [(u32, &str); 7] = [
    (0, "Don't delete any"),
    (60 * 60, "Last hour"),
    (6 * 60 * 60, "Last 6 hours"),
    (12 * 60 * 60, "Last 12 hours"),
    (24 * 60 * 60, "Last day"),
    (3 * 24 * 60 * 60, "Last 3 days"),
    (7 * 24 * 60 * 60, "Last 7 days"),
];

const SILENCE: [(u32, &str); 6] = [
    (60, "60 seconds"),
    (5 * 60, "5 minutes"),
    (10 * 60, "10 minutes"),
    (60 * 60, "1 hour"),
    (24 * 60 * 60, "1 day"),
    (7 * 24 * 60 * 60, "1 week"),
];

fn task_item(
    key: &str,
    label: &str,
    glyph: &'static rune::Icon,
    danger: bool,
    (guild, user, task): (GuildId, UserId, MemberTask),
    p: &Palette,
) -> El {
    menu_item(key, label, Some(glyph), danger, p)
        .on_press(move |s: &mut State| s.open_member_task(guild, user, task))
}

fn voice_items(client: &ClientScreen, user: UserId, p: &Palette) -> Vec<El> {
    let Place::Guild(guild) = client.place else {
        return Vec::new();
    };
    let cache = client.session.cache();
    let powers = cache.member_powers(guild, user);
    let Some(state) = cache.voice_state(guild, user) else {
        return Vec::new();
    };
    let (muted, deafened) = (state.mute, state.deaf);
    let movable = powers.relocate && !cache.voice_destinations(guild, user).is_empty();
    drop(cache);
    let toggle = |key: &str, label: &str, on: bool, change: fn(bool) -> MemberChange| {
        menu_item(key, label, on.then_some(&icons::CHECK), false, p)
            .role("menuitemcheckbox")
            .checked(on)
            .on_press(move |s: &mut State| s.change_member(user, change(!on)))
    };
    [
        powers
            .mute
            .then(|| toggle("member-mute", "Server mute", muted, MemberChange::Mute)),
        powers.deafen.then(|| {
            toggle(
                "member-deafen",
                "Server deafen",
                deafened,
                MemberChange::Deafen,
            )
        }),
        movable.then(|| {
            task_item(
                "member-move",
                "Move to another channel",
                &icons::VOICE,
                false,
                (guild, user, MemberTask::Move),
                p,
            )
        }),
        powers.relocate.then(|| {
            menu_item(
                "member-disconnect",
                "Disconnect",
                Some(&icons::HANG_UP),
                true,
                p,
            )
            .on_press(move |s: &mut State| s.change_member(user, MemberChange::Move(None)))
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub(in crate::view) fn menu(
    list: El,
    client: &ClientScreen,
    user: UserId,
    spot: Spot,
    p: &Palette,
) -> El {
    let Place::Guild(guild) = client.place else {
        return list;
    };
    let (powers, silenced, own, name) = {
        let cache = client.session.cache();
        (
            cache.member_powers(guild, user),
            cache.timed_out_until(guild, user).is_some(),
            cache.me().is_some_and(|me| me.id == user),
            name_in(&cache, guild, user),
        )
    };
    let about = [
        Some(
            menu_item(
                "member-profile",
                "View profile",
                Some(&icons::PERSON),
                false,
                p,
            )
            .on_press(move |s: &mut State| s.open_profile(user, spot.into())),
        ),
        (!own).then(|| {
            menu_item("member-message", "Message", Some(&icons::CHAT), false, p).on_press(
                move |s: &mut State| {
                    s.close_context();
                    s.open_dm(user);
                },
            )
        }),
    ];
    let details = [
        powers.nickname.then(|| {
            task_item(
                "member-nickname",
                "Change nickname",
                &icons::PENCIL,
                false,
                (guild, user, MemberTask::Nickname),
                p,
            )
        }),
        powers.roles.then(|| {
            task_item(
                "member-roles",
                "Roles",
                &icons::SHIELD,
                false,
                (guild, user, MemberTask::Roles),
                p,
            )
        }),
    ];
    let removal = [
        (powers.time_out && silenced).then(|| {
            menu_item(
                "member-end-time-out",
                "Remove time out",
                Some(&icons::BELL),
                false,
                p,
            )
            .on_press(move |s: &mut State| s.change_member(user, MemberChange::TimeOut(None)))
        }),
        (powers.time_out && !silenced).then(|| {
            task_item(
                "member-time-out",
                &format!("Time out {name}"),
                &icons::BELL_OFF,
                true,
                (guild, user, MemberTask::TimeOut),
                p,
            )
        }),
        powers.kick.then(|| {
            task_item(
                "member-kick",
                &format!("Kick {name}"),
                &icons::REMOVE_PERSON,
                true,
                (guild, user, MemberTask::Kick),
                p,
            )
        }),
        powers.ban.then(|| {
            task_item(
                "member-ban",
                &format!("Ban {name}"),
                &icons::BAN,
                true,
                (guild, user, MemberTask::Ban),
                p,
            )
        }),
    ];
    let groups: [Vec<El>; 4] = [
        about.into_iter().flatten().collect(),
        details.into_iter().flatten().collect(),
        voice_items(client, user, p),
        removal.into_iter().flatten().collect(),
    ];
    let mut list = list;
    for (index, group) in groups
        .into_iter()
        .filter(|group| !group.is_empty())
        .enumerate()
    {
        list = list
            .children((index > 0).then(|| menu_divider(p)))
            .children(group);
    }
    at_spot(list, Side::Right)
}

fn reason(dialog: &MemberDialog, p: &Palette) -> El {
    labeled(
        "Reason",
        col()
            .w_full()
            .gap(4.0)
            .child(
                input(
                    &dialog.reason,
                    "member-reason",
                    "Reason",
                    "Optional",
                    Field::Reason,
                    p,
                )
                .on_submit(|s: &mut State, _tx| s.submit_member_task()),
            )
            .child(note("People who can see the audit log can read this.", p)),
        p,
    )
}

fn scrolling(key: &str, rows: Vec<El>, p: &Palette) -> El {
    let list = col()
        .key(key.to_owned())
        .w_full()
        .max_h(320.0)
        .gap(1.0)
        .scroll(ScrollSpec::default());
    if rows.is_empty() {
        list.child(note("Nothing to choose from", p).padding(8.0))
    } else {
        list.children(rows)
    }
}

fn roles(dialog: &MemberDialog, client: &ClientScreen, p: &Palette) -> El {
    let cache = client.session.cache();
    let held: Vec<_> = cache
        .member_roles(dialog.guild, dialog.user)
        .into_iter()
        .map(|role| role.id)
        .collect();
    let rows = cache
        .assignable_roles(dialog.guild)
        .into_iter()
        .map(|role| {
            let id = role.id;
            let given = held.contains(&id);
            let color = (role.color != 0)
                .then(|| discord_color(role.color))
                .flatten();
            row()
                .key(format!("member-role-{id}"))
                .w_full()
                .min_h(38.0)
                .px(8.0)
                .gap(10.0)
                .center_y()
                .radius(8.0)
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("checkbox")
                .label(role.name.clone())
                .checked(given)
                .focusable(true)
                .on_press(move |s: &mut State| s.set_member_role(id, !given))
                .child(
                    el().size(12.0, 12.0)
                        .radius(6.0)
                        .fill(color.unwrap_or(p.muted)),
                )
                .child(
                    text(role.name.as_str())
                        .font(BODY)
                        .color(p.text)
                        .truncate()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(checkbox(given, 20.0, p))
        })
        .collect();
    drop(cache);
    scrolling("member-role-list", rows, p)
}

fn destinations(dialog: &MemberDialog, client: &ClientScreen, p: &Palette) -> El {
    let cache = client.session.cache();
    let rows = cache
        .voice_destinations(dialog.guild, dialog.user)
        .into_iter()
        .map(|channel| {
            let id = channel.id;
            let label = cache.channel_label(channel);
            row()
                .key(format!("move-to-{id}"))
                .w_full()
                .min_h(38.0)
                .px(8.0)
                .gap(10.0)
                .center_y()
                .radius(8.0)
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("button")
                .label(label.clone())
                .focusable(true)
                .on_press(move |s: &mut State| s.move_member(id))
                .child(icon(&icons::VOICE, 16.0).color(p.muted))
                .child(text(label).font(BODY).color(p.text).truncate())
        })
        .collect();
    drop(cache);
    scrolling("move-list", rows, p)
}

pub(super) fn view(dialog: &MemberDialog, client: &ClientScreen, p: &Palette) -> El {
    let name = name_in(&client.session.cache(), dialog.guild, dialog.user);
    let submit = |s: &mut State| s.submit_member_task();
    let done = || {
        row().w_full().justify_end().child(
            button("manage-done", "Done", Tone::Secondary, p)
                .on_press(|s: &mut State| s.close_dialog()),
        )
    };
    let explained = |title: &str, detail: &str| {
        card()
            .child(heading(title, p))
            .child(text(detail.to_owned()).font(BODY).color(p.muted).wrap())
    };
    let body = match dialog.task {
        MemberTask::Kick => explained(
            &format!("Kick {name}"),
            "They can come back if someone gives them a new invite.",
        )
        .child(reason(dialog, p))
        .children(problem(client, p))
        .child(footer(client, "Kick", Tone::Danger, p, submit)),
        MemberTask::Ban => explained(
            &format!("Ban {name}"),
            "They can't come back until someone unbans them.",
        )
        .child(labeled(
            "Delete their messages",
            choices(
                "ban-delete",
                &DELETE,
                dialog.delete_seconds,
                p,
                |s, seconds| s.change_member_task(|task| task.delete_seconds = seconds),
            ),
            p,
        ))
        .child(reason(dialog, p))
        .children(problem(client, p))
        .child(footer(client, "Ban", Tone::Danger, p, submit)),
        MemberTask::TimeOut => explained(
            &format!("Time out {name}"),
            "They can't send messages, react or talk in voice until it ends.",
        )
        .child(labeled(
            "For how long",
            choices("time-out", &SILENCE, dialog.seconds, p, |s, seconds| {
                s.change_member_task(|task| task.seconds = seconds);
            }),
            p,
        ))
        .child(reason(dialog, p))
        .children(problem(client, p))
        .child(footer(client, "Time out", Tone::Danger, p, submit)),
        MemberTask::Nickname => card()
            .child(heading("Change nickname", p))
            .child(
                input(
                    &dialog.nickname,
                    "member-nickname-field",
                    "Nickname",
                    &name,
                    Field::Nickname,
                    p,
                )
                .on_submit(|s: &mut State, _tx| s.submit_member_task()),
            )
            .child(
                text("Only this server sees it. Leave it empty to use their normal name.")
                    .font(SMALL)
                    .color(p.muted)
                    .wrap(),
            )
            .children(problem(client, p))
            .child(footer(client, "Save", Tone::Primary, p, submit)),
        MemberTask::Roles => card()
            .child(heading(&format!("Roles for {name}"), p))
            .child(note(
                "You can only give and take roles below your highest one.",
                p,
            ))
            .child(roles(dialog, client, p))
            .children(problem(client, p))
            .child(done()),
        MemberTask::Move => card()
            .child(heading(&format!("Move {name}"), p))
            .child(destinations(dialog, client, p))
            .child(done()),
    };
    framed(&name, body, p)
}
