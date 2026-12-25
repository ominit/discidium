use discidium_core::model::RelationshipKind;
use rune::{Align, El, Icon, Side, Tx};

use super::super::controls::{menu, menu_divider, menu_item};
use crate::icons;
use crate::palette::Palette;
use crate::snapshot::ProfileView;
use crate::state::profile::ProfileTab;
use crate::state::{Spot, State};

pub(super) fn view(profile: &ProfileView, full: bool, p: &Palette) -> El {
    let groups = [
        shortcuts(profile, full, p),
        relationship(profile, p),
        manage(profile, p),
        copy(profile, p),
    ];
    let mut list = menu("profile-menu", p)
        .label(format!("Actions for {}", profile.name))
        .modal(true, |s: &mut State| s.close_profile_menu());
    for (index, group) in groups
        .into_iter()
        .filter(|group| !group.is_empty())
        .enumerate()
    {
        list = list
            .children((index > 0).then(|| menu_divider(p)))
            .children(group);
    }
    list.anchored("profile-more", Side::Bottom, Align::End, 6.0)
}

fn item(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    danger: bool,
    p: &Palette,
    act: impl Fn(&mut State) + 'static,
) -> El {
    menu_item(key, label, Some(glyph), danger, p).on_press(move |s: &mut State| {
        s.close_profile_menu();
        act(s);
    })
}

fn shortcuts(profile: &ProfileView, full: bool, p: &Palette) -> Vec<El> {
    let id = profile.id;
    let whole = (!full).then(|| {
        item(
            "profile-view-full",
            "View full profile",
            &icons::ID,
            false,
            p,
            move |s| s.show_full_profile(id, ProfileTab::About),
        )
    });
    let chat = profile.can_message.then(|| {
        item(
            "profile-chat",
            "Open chat",
            &icons::CHAT,
            false,
            p,
            move |s| s.open_dm(id),
        )
    });
    whole.into_iter().chain(chat).collect()
}

fn relationship(profile: &ProfileView, p: &Palette) -> Vec<El> {
    if !profile.can_block {
        return Vec::new();
    }
    let id = profile.id;
    let ended = match profile.relationship {
        Some(RelationshipKind::Friend) => Some(item(
            "profile-unfriend",
            "Remove friend",
            &icons::REMOVE_PERSON,
            true,
            p,
            move |s| s.unfriend(id),
        )),
        Some(RelationshipKind::Outgoing) => Some(item(
            "profile-cancel-request",
            "Cancel friend request",
            &icons::REMOVE_PERSON,
            true,
            p,
            move |s| s.remove_friend(id),
        )),
        Some(
            RelationshipKind::Incoming
            | RelationshipKind::Blocked
            | RelationshipKind::None
            | RelationshipKind::Unknown(_),
        )
        | None => None,
    };
    let block = if profile.relationship == Some(RelationshipKind::Blocked) {
        item(
            "profile-unblock",
            "Unblock",
            &icons::BAN,
            false,
            p,
            move |s| s.remove_friend(id),
        )
    } else {
        item("profile-block", "Block", &icons::BAN, true, p, move |s| {
            s.block(id);
        })
    };
    ended.into_iter().chain([block]).collect()
}

fn manage(profile: &ProfileView, p: &Palette) -> Vec<El> {
    let id = profile.id;
    let entry = profile.manageable.then(|| {
        menu_item(
            "profile-manage",
            "Manage member",
            Some(&icons::SHIELD),
            false,
            p,
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.close_profile_menu();
            s.open_member_menu(id, Spot::of(tx));
        })
    });
    entry.into_iter().collect()
}

fn copy(profile: &ProfileView, p: &Palette) -> Vec<El> {
    let id = profile.id;
    vec![
        menu_item(
            "profile-copy-id",
            "Copy user ID",
            Some(&icons::COPY),
            false,
            p,
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.copy(id.to_string());
            s.close_profile_menu();
        }),
    ]
}
