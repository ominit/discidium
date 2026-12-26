use rune::{El, Side, Tx};

use discidium_core::model::{ChannelId, ChannelKind, UserId};
use discidium_core::{ALERT_ALL, ALERT_MENTIONS, ALERT_NOTHING};

use super::controls::{at_spot, menu, menu_divider, menu_item, section};
use super::servers::{first_tab, member_menu};
use crate::icons;
use crate::palette::Palette;
use crate::snapshot::ChannelLook;
use crate::state::channels::ChannelTab;
use crate::state::servers::MemberTask;
use crate::state::{ClientScreen, ContextTarget, Spot, State};

fn friend(list: El, user: UserId, spot: Spot, p: &Palette) -> El {
    list.child(
        menu_item(
            "friend-profile",
            "View profile",
            Some(&icons::PERSON),
            false,
            p,
        )
        .on_press(move |s: &mut State| s.open_profile(user, spot.into())),
    )
    .child(
        menu_item("friend-message", "Message", Some(&icons::CHAT), false, p)
            .on_press(move |s: &mut State| s.open_dm(user)),
    )
    .child(menu_divider(p))
    .child(
        menu_item(
            "friend-remove",
            "Remove friend",
            Some(&icons::REMOVE_PERSON),
            true,
            p,
        )
        .on_press(move |s: &mut State| s.unfriend(user)),
    )
    .child(
        menu_item("friend-block", "Block", Some(&icons::BAN), true, p)
            .on_press(move |s: &mut State| s.block(user)),
    )
}

fn channel_tools(
    client: &ClientScreen,
    channel: ChannelId,
    look: ChannelLook,
    p: &Palette,
) -> Vec<El> {
    let cache = client.session.cache();
    let Some(info) = cache.channel(channel) else {
        return Vec::new();
    };
    let powers = cache.channel_powers(info);
    let guild = info
        .guild_id
        .filter(|guild| look == ChannelLook::Category && cache.server_powers(*guild).channels);
    drop(cache);
    let what = if look == ChannelLook::Category {
        "category"
    } else {
        "channel"
    };
    let page = if powers.edit {
        Some(ChannelTab::Overview)
    } else {
        powers.permissions.then_some(ChannelTab::Permissions)
    };
    [
        guild.map(|guild| {
            menu_item(
                "context-new-channel",
                "Create channel",
                Some(&icons::PLUS),
                false,
                p,
            )
            .on_press(move |s: &mut State| {
                s.new_channel(guild, Some(channel), ChannelKind::Text);
            })
        }),
        page.map(|tab| {
            menu_item(
                "context-edit-channel",
                &format!("Edit {what}"),
                Some(&icons::SETTINGS),
                false,
                p,
            )
            .on_press(move |s: &mut State| s.open_channel_settings(channel, tab))
        }),
        powers.edit.then(|| {
            menu_item(
                "context-delete-channel",
                &format!("Delete {what}"),
                Some(&icons::TRASH),
                true,
                p,
            )
            .on_press(move |s: &mut State| s.delete_channel(channel))
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub fn view(client: &ClientScreen, p: &Palette) -> Option<El> {
    let target = client.context?;
    let snapshot = &client.snapshot;
    let mut list = menu("context-menu", p)
        .label("Actions")
        .modal(true, |s: &mut State| s.close_context())
        .modal_secondary_repost(true);
    if let ContextTarget::Friend(user) = target {
        return Some(at_spot(friend(list, user, client.spot, p), Side::Right));
    }
    if let ContextTarget::Member(user) = target {
        return Some(member_menu(list, client, user, client.spot, p));
    }
    list = list.child(
        menu_item(
            "context-read",
            "Mark as read",
            Some(&icons::CHECK_ALL),
            false,
            p,
        )
        .on_press(move |s: &mut State| s.mark_read(target)),
    );
    let mute = |muted: bool| {
        menu_item(
            "context-mute",
            if muted { "Unmute" } else { "Mute" },
            Some(if muted {
                &icons::BELL
            } else {
                &icons::BELL_OFF
            }),
            false,
            p,
        )
        .on_press(move |s: &mut State| s.toggle_mute(target))
    };
    list = match target {
        ContextTarget::Guild(guild) => {
            let item = snapshot.guilds().find(|item| item.id == guild)?;
            let powers = client.session.cache().server_powers(guild);
            let me = snapshot
                .me
                .as_ref()
                .map(|me| me.id)
                .filter(|me| client.session.cache().member_powers(guild, *me).nickname);
            if powers.invite {
                list = list.child(
                    menu_item(
                        "context-invite",
                        "Invite people",
                        Some(&icons::ADD_PERSON),
                        false,
                        p,
                    )
                    .on_press(move |s: &mut State| s.invite_people(guild, None)),
                );
            }
            if powers.channels {
                for (key, label, kind) in [
                    ("context-new-channel", "Create channel", ChannelKind::Text),
                    (
                        "context-new-category",
                        "Create category",
                        ChannelKind::Category,
                    ),
                ] {
                    list = list.child(
                        menu_item(key, label, Some(&icons::PLUS), false, p)
                            .on_press(move |s: &mut State| s.new_channel(guild, None, kind)),
                    );
                }
            }
            if let Some(me) = me {
                list = list.child(
                    menu_item(
                        "context-nickname",
                        "Change my nickname",
                        Some(&icons::PENCIL),
                        false,
                        p,
                    )
                    .on_press(move |s: &mut State| {
                        s.open_member_task(guild, me, MemberTask::Nickname);
                    }),
                );
            }
            if let Some(tab) = first_tab(powers) {
                list = list.child(
                    menu_item(
                        "context-server",
                        "Server settings",
                        Some(&icons::SETTINGS),
                        false,
                        p,
                    )
                    .on_press(move |s: &mut State| s.open_server(guild, tab)),
                );
            }
            list = list
                .child(mute(item.muted))
                .child(menu_divider(p))
                .child(section("Notify me about", p).px(10.0).py(4.0));
            for (level, key, label) in [
                (ALERT_ALL, "alerts-all", "All messages"),
                (ALERT_MENTIONS, "alerts-mentions", "Only mentions"),
                (ALERT_NOTHING, "alerts-nothing", "Nothing"),
            ] {
                let chosen = level == item.alerts;
                list = list.child(
                    menu_item(key, label, chosen.then_some(&icons::CHECK), false, p)
                        .role("menuitemradio")
                        .checked(chosen)
                        .on_press(move |s: &mut State| s.set_alerts(guild, level)),
                );
            }
            if powers.delete {
                return Some(at_spot(
                    list.child(menu_divider(p)).child(
                        menu_item(
                            "context-delete-server",
                            "Delete server",
                            Some(&icons::TRASH),
                            true,
                            p,
                        )
                        .on_press(move |s: &mut State| s.delete_server(guild)),
                    ),
                    Side::Right,
                ));
            }
            if powers.owns {
                return Some(at_spot(list, Side::Right));
            }
            list.child(menu_divider(p)).child(
                menu_item(
                    "context-leave",
                    "Leave server",
                    Some(&icons::LOG_OUT),
                    true,
                    p,
                )
                .on_press(move |s: &mut State| s.leave_guild(guild)),
            )
        }
        ContextTarget::Channel(channel) => {
            let item = snapshot.channels.iter().find(|item| item.id == channel)?;
            match item.look {
                ChannelLook::Person | ChannelLook::Group => {
                    let label = if item.look == ChannelLook::Group {
                        "Leave group"
                    } else {
                        "Close conversation"
                    };
                    list.children((item.look == ChannelLook::Group).then(|| {
                        menu_item(
                            "context-group",
                            "Group settings",
                            Some(&icons::SETTINGS),
                            false,
                            p,
                        )
                        .on_press(move |s: &mut State| s.open_group_edit(channel))
                    }))
                    .child(menu_divider(p))
                    .child(
                        menu_item(
                            "context-close",
                            label,
                            Some(&icons::CLOSE),
                            item.look == ChannelLook::Group,
                            p,
                        )
                        .on_press(move |s: &mut State| s.close_dm(channel)),
                    )
                }
                ChannelLook::Text
                | ChannelLook::Announcement
                | ChannelLook::Forum
                | ChannelLook::Voice
                | ChannelLook::Category
                | ChannelLook::Thread => {
                    list = list.child(mute(item.muted));
                    let invites_to = {
                        let cache = client.session.cache();
                        cache
                            .channel(channel)
                            .filter(|channel| cache.can_invite_to(channel))
                            .and_then(|channel| channel.guild_id)
                    };
                    list = list.children(channel_tools(client, channel, item.look, p));
                    if let Some(guild) = invites_to {
                        list = list.child(
                            menu_item(
                                "context-invite",
                                "Invite people",
                                Some(&icons::ADD_PERSON),
                                false,
                                p,
                            )
                            .on_press(move |s: &mut State| {
                                s.invite_people(guild, Some(channel));
                            }),
                        );
                    }
                    let link = client
                        .session
                        .cache()
                        .channel(channel)
                        .and_then(|channel| channel.guild_id)
                        .map(|guild| format!("https://discord.com/channels/{guild}/{channel}"));
                    match link {
                        Some(link) if item.look != ChannelLook::Category => list.child(
                            menu_item("context-link", "Copy link", Some(&icons::LINK), false, p)
                                .on_press(move |s: &mut State, tx: &mut Tx| {
                                    tx.copy(link.clone());
                                    s.close_context();
                                }),
                        ),
                        Some(_) | None => list,
                    }
                }
            }
        }
        ContextTarget::Friend(_) | ContextTarget::Member(_) => list,
    };
    Some(at_spot(list, Side::Right))
}
