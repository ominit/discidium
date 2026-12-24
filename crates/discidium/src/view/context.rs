use rune::{El, Side, Tx};

use discidium_core::model::UserId;
use discidium_core::{ALERT_ALL, ALERT_MENTIONS, ALERT_NOTHING};

use super::controls::{at_spot, menu, menu_divider, menu_item, section};
use crate::icons;
use crate::palette::Palette;
use crate::snapshot::ChannelLook;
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
        .on_press(move |s: &mut State| s.open_profile(user, spot)),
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
                    list.child(menu_divider(p)).child(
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
        ContextTarget::Friend(_) => list,
    };
    Some(at_spot(list, Side::Right))
}
