use discidium_core::model::{RelationshipKind, User};
use rune::{El, ScrollSpec, Tx, col, el, icon, row, text, text_input};

use super::avatar;
use super::controls::{Tone, button, dialog, icon_button, note, section};
use super::group::{person, search_field};
use crate::format::initials;
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, BODY_STRONG, Palette, SMALL, TITLE};
use crate::state::group_edit::GroupEdit;
use crate::state::groups::MOST_PEOPLE;
use crate::state::pictures::PictureFor;
use crate::state::{ClientScreen, Confirm, GroupDialog, State};

struct Shown {
    owned: bool,
    has_picture: bool,
    picture: Option<String>,
    label: String,
    people: Vec<(User, bool)>,
}

fn shown(client: &ClientScreen, edit: &GroupEdit) -> Option<Shown> {
    let cache = client.session.cache();
    let group = cache.channel(edit.group)?;
    let me = cache.me()?;
    let mut people = vec![(me.clone(), group.owner_id == Some(me.id))];
    people.extend(
        cache
            .recipients(group)
            .into_iter()
            .filter(|user| user.id != me.id)
            .map(|user| (user.clone(), group.owner_id == Some(user.id))),
    );
    Some(Shown {
        owned: group.owner_id == Some(me.id),
        has_picture: group.icon.is_some(),
        picture: group.icon_url(96),
        label: cache.channel_label(group),
        people,
    })
}

fn member(
    edit: &GroupEdit,
    (user, owner): &(User, bool),
    manageable: bool,
    images: &Images,
    p: &Palette,
) -> El {
    let (group, id) = (edit.group, user.id);
    let image = user.avatar_url(96);
    let image = image.as_deref().and_then(|url| images.get(url));
    row()
        .key(format!("group-person-{id}"))
        .w_full()
        .h(44.0)
        .gap(10.0)
        .center_y()
        .child(avatar(
            &initials(user.display_name()),
            id.get(),
            32.0,
            image,
        ))
        .child(
            text(user.display_name().to_owned())
                .font(BODY_STRONG)
                .color(p.heading)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .children(owner.then(|| {
            el().size(16.0, 16.0)
                .role("img")
                .label("Owner")
                .help("Owner")
                .child(icon(&icons::CROWN, 16.0).color(p.idle))
        }))
        .child(el().grow(1.0))
        .children(manageable.then(|| {
            row()
                .gap(4.0)
                .child(
                    icon_button(
                        format!("group-owner-{id}"),
                        "Make owner",
                        &icons::CROWN,
                        32.0,
                        p,
                    )
                    .on_press(move |s: &mut State| s.ask_in_group(Confirm::HandOver(group, id))),
                )
                .child(
                    icon_button(
                        format!("group-remove-{id}"),
                        "Remove from group",
                        &icons::REMOVE_PERSON,
                        32.0,
                        p,
                    )
                    .on_press(move |s: &mut State| {
                        s.ask_in_group(Confirm::RemoveFromGroup(group, id));
                    }),
                )
        }))
}

fn adding(
    adding: &GroupDialog,
    client: &ClientScreen,
    shown: &Shown,
    images: &Images,
    p: &Palette,
) -> El {
    let left = MOST_PEOPLE.saturating_sub(shown.people.len() - 1 + adding.chosen.len());
    let friends = client.snapshot.friends.iter().filter(|friend| {
        friend.kind == RelationshipKind::Friend
            && friend.matches(&adding.query.text)
            && !shown.people.iter().any(|(user, _)| user.id == friend.id)
    });
    let hint = match left {
        0 => "That's everyone who fits in a group.".to_owned(),
        1 => "You can add 1 more friend.".to_owned(),
        left => format!("You can add {left} more friends."),
    };
    col()
        .w_full()
        .gap(6.0)
        .child(note(&hint, p))
        .child(
            search_field(&adding.query, "adding-field", p)
                .on_edit(|s: &mut State| s.adding_field())
                .on_submit(|s: &mut State, _tx| s.add_to_group()),
        )
        .child(
            col()
                .key("adding-friends")
                .w_full()
                .h(220.0)
                .scroll(ScrollSpec::default())
                .children(friends.map(|friend| {
                    let id = friend.id;
                    person(friend, adding.chosen.contains(&id), images, p)
                        .on_press(move |s: &mut State| s.toggle_adding(id))
                })),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .justify_end()
                .child(
                    button("adding-cancel", "Back", Tone::Secondary, p)
                        .on_press(|s: &mut State| s.stop_adding()),
                )
                .child(
                    button("adding-done", "Add to group", Tone::Primary, p)
                        .opacity(if adding.chosen.is_empty() { 0.5 } else { 1.0 })
                        .on_press(|s: &mut State| s.add_to_group()),
                ),
        )
}

fn looks(edit: &GroupEdit, shown: &Shown, images: &Images, p: &Palette) -> El {
    let group = edit.group;
    let picture = shown.picture.as_deref().and_then(|url| images.get(url));
    row()
        .w_full()
        .gap(16.0)
        .center_y()
        .child(avatar(&initials(&shown.label), group.get(), 72.0, picture))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(8.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text_input(&edit.name, BODY)
                                .single_line()
                                .key("group-name")
                                .label("Group name")
                                .placeholder(shown.label.as_str(), p.faint)
                                .color(p.text)
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .padding(8.0)
                                .radius(8.0)
                                .fill(p.chat)
                                .border(1.0, p.outline)
                                .on_edit(|s: &mut State| s.group_name())
                                .on_submit(|s: &mut State, _tx| s.save_group_name()),
                        )
                        .child(
                            button("group-rename", "Rename", Tone::Secondary, p)
                                .on_press(|s: &mut State| s.save_group_name()),
                        ),
                )
                .child(
                    row()
                        .gap(8.0)
                        .child(
                            button("group-picture", "Change picture", Tone::Secondary, p).on_press(
                                move |s: &mut State, tx: &mut Tx| {
                                    s.choose_picture(PictureFor::Group(group), tx);
                                },
                            ),
                        )
                        .children(shown.has_picture.then(|| {
                            button("group-picture-remove", "Remove picture", Tone::Secondary, p)
                                .on_press(move |s: &mut State| s.remove_group_picture(group))
                        })),
                ),
        )
}

pub(super) fn view(
    edit: &GroupEdit,
    client: &ClientScreen,
    images: &Images,
    p: &Palette,
) -> Option<El> {
    let shown = shown(client, edit)?;
    let me = client.session.cache().me()?.id;
    let body = match &edit.adding {
        Some(open) => adding(open, client, &shown, images, p),
        None => col()
            .w_full()
            .gap(8.0)
            .child(looks(edit, &shown, images, p))
            .child(
                row()
                    .w_full()
                    .pt(8.0)
                    .center_y()
                    .justify_between()
                    .child(section("People", p))
                    .children((shown.people.len() <= MOST_PEOPLE).then(|| {
                        button("group-add", "Add friends", Tone::Secondary, p)
                            .on_press(|s: &mut State| s.start_adding())
                    })),
            )
            .child(
                col()
                    .key("group-people")
                    .w_full()
                    .max_h(300.0)
                    .scroll(ScrollSpec::default())
                    .children(shown.people.iter().map(|known| {
                        let manageable = shown.owned && known.0.id != me;
                        member(edit, known, manageable, images, p)
                    })),
            )
            .children((!shown.owned).then(|| {
                text("Only the owner can remove people or hand over the group.")
                    .font(SMALL)
                    .color(p.faint)
                    .wrap()
            })),
    };
    let card = col()
        .w(480.0)
        .padding(20.0)
        .gap(14.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(text("Group settings").font(TITLE).color(p.heading))
                .child(
                    icon_button("close-group-settings", "Close", &icons::CLOSE, 32.0, p)
                        .on_press(|s: &mut State| s.close_group_edit()),
                ),
        )
        .child(body);
    Some(dialog(
        "group-settings",
        "Group settings",
        p,
        |s: &mut State| s.close_group_edit(),
        card,
    ))
}
