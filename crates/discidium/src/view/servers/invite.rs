use discidium_core::model::RelationshipKind;
use rune::{El, ScrollSpec, Tx, col, row, text};

use super::{card, choices, framed, heading, input, labeled, problem};
use crate::images::Images;
use crate::palette::{BODY, Palette};
use crate::state::servers::{Field, InviteDialog};
use crate::state::{ClientScreen, State};
use crate::view::controls::{Tone, button, note, spinner};

pub(super) const AGES: [(u32, &str); 7] = [
    (30 * 60, "30 minutes"),
    (60 * 60, "1 hour"),
    (6 * 60 * 60, "6 hours"),
    (12 * 60 * 60, "12 hours"),
    (24 * 60 * 60, "1 day"),
    (7 * 24 * 60 * 60, "7 days"),
    (0, "Never"),
];

const USES: [(u32, &str); 7] = [
    (0, "No limit"),
    (1, "1 use"),
    (5, "5 uses"),
    (10, "10 uses"),
    (25, "25 uses"),
    (50, "50 uses"),
    (100, "100 uses"),
];

fn link_row(dialog: &InviteDialog, client: &ClientScreen, p: &Palette) -> El {
    let line = row()
        .key("invite-link")
        .w_full()
        .min_h(44.0)
        .pl(12.0)
        .pr(5.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(p.chat)
        .border(1.0, p.outline);
    if dialog.made != dialog.wanted {
        return line
            .child(
                note("Make a new link to use these settings.", p)
                    .grow(1.0)
                    .shrink(),
            )
            .child(
                button("invite-renew", "Make link", Tone::Primary, p)
                    .on_press(|s: &mut State| s.renew_invite()),
            );
    }
    match &dialog.invite {
        Some(invite) => {
            let link = invite.link();
            let copied = link.clone();
            line.child(
                text(link)
                    .font(BODY)
                    .color(p.text)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .child(
                button("invite-copy", "Copy", Tone::Primary, p)
                    .on_press(move |_s: &mut State, tx: &mut Tx| tx.copy(copied.clone())),
            )
        }
        None if client.manage.busy.is_some() => line.child(spinner(18.0, p)),
        None => line
            .child(note("There's no link yet.", p).grow(1.0).shrink())
            .child(
                button("invite-renew", "Try again", Tone::Primary, p)
                    .on_press(|s: &mut State| s.renew_invite()),
            ),
    }
}

fn friends(dialog: &InviteDialog, client: &ClientScreen, images: &Images, p: &Palette) -> El {
    let cache = client.session.cache();
    let query = dialog.search.text.trim().to_lowercase();
    let ready = dialog.invite.is_some() && dialog.made == dialog.wanted;
    let rows: Vec<El> = cache
        .relationships()
        .into_iter()
        .filter(|(user, kind)| {
            *kind == RelationshipKind::Friend
                && (user.display_name().to_lowercase().contains(&query)
                    || user.username.to_lowercase().contains(&query))
        })
        .map(|(user, _)| {
            let id = user.id;
            let sent = dialog.sent.contains(&id);
            let sending = dialog.sending.iter().any(|(_, to)| *to == id);
            let row = super::person(user, user.display_name(), &user.handle(), images, p)
                .key(format!("invite-friend-{id}"));
            if sent {
                row.child(note("Sent", p))
            } else if sending {
                row.child(spinner(18.0, p))
            } else {
                row.child(
                    button(format!("invite-send-{id}"), "Send", Tone::Secondary, p)
                        .label(format!("Send the invite to {}", user.display_name()))
                        .opacity(if ready { 1.0 } else { 0.5 })
                        .on_press(move |s: &mut State| {
                            if ready {
                                s.send_invite(id);
                            }
                        }),
                )
            }
        })
        .collect();
    drop(cache);
    let list = col()
        .key("invite-friends")
        .w_full()
        .h(180.0)
        .gap(1.0)
        .scroll(ScrollSpec::default());
    col()
        .w_full()
        .gap(6.0)
        .child(input(
            &dialog.search,
            "invite-search",
            "Search friends",
            "Search friends",
            Field::InviteSearch,
            p,
        ))
        .child(if rows.is_empty() {
            list.child(note("No friends to show", p).padding(8.0))
        } else {
            list.children(rows)
        })
}

pub(super) fn view(
    dialog: &InviteDialog,
    client: &ClientScreen,
    images: &Images,
    p: &Palette,
) -> El {
    let cache = client.session.cache();
    let name = cache
        .guild(dialog.guild)
        .and_then(|guild| guild.name.clone())
        .unwrap_or_else(|| "this server".to_owned());
    let place = super::channel_name(&cache, dialog.channel);
    drop(cache);
    let title = format!("Invite people to {name}");
    let place = format!("They'll start in {place}.");
    let has_friends = client.session.capabilities().relationships;
    let body = card()
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(heading(&title, p))
                .child(note(&place, p)),
        )
        .children(
            has_friends.then(|| labeled("Send to a friend", friends(dialog, client, images, p), p)),
        )
        .child(labeled("Invite link", link_row(dialog, client, p), p))
        .child(labeled(
            "Expires after",
            choices("invite-age", &AGES, dialog.wanted.max_age, p, |s, age| {
                s.change_invite(|invite| invite.max_age = age);
            }),
            p,
        ))
        .child(labeled(
            "Limit",
            choices(
                "invite-uses",
                &USES,
                dialog.wanted.max_uses,
                p,
                |s, uses| {
                    s.change_invite(|invite| invite.max_uses = uses);
                },
            ),
            p,
        ))
        .children(problem(client, p))
        .child(
            row().w_full().justify_end().child(
                button("invite-done", "Done", Tone::Secondary, p)
                    .on_press(|s: &mut State| s.close_dialog()),
            ),
        );
    framed("Invite people", body, p)
}
