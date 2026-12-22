use rune::{Align, Cursor, El, Side, col, row, text};

use discidium_core::{ALERT_ALL, ALERT_MENTIONS, ALERT_NOTHING};

use crate::palette::{LABEL, Palette, SMALL};
use crate::snapshot::ChannelLook;
use crate::state::{ClientScreen, ContextTarget, State};

fn entry(key: &str, label: &str, p: &Palette) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .h(30.0)
        .px(8.0)
        .center_y()
        .radius(4.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("menuitem")
        .label(label.to_owned())
        .focusable(true)
        .child(text(label.to_owned()).font(SMALL).color(p.text))
}

pub fn view(client: &ClientScreen, p: &Palette) -> Option<El> {
    let target = client.context?;
    let snapshot = &client.snapshot;
    let mut alerts = None;
    let (anchor, title, muted, mutable) = match target {
        ContextTarget::Guild(guild) => {
            let item = snapshot.guilds().find(|item| item.id == guild)?;
            alerts = Some(item.alerts);
            (
                format!("guild-{guild}"),
                item.name.clone(),
                item.muted,
                true,
            )
        }
        ContextTarget::Channel(channel) => {
            let item = snapshot.channels.iter().find(|item| item.id == channel)?;
            let mutable = !matches!(item.look, ChannelLook::Person | ChannelLook::Group);
            (
                format!("channel-{channel}"),
                item.label.clone(),
                item.muted,
                mutable,
            )
        }
    };
    let mut menu = col()
        .key("context-menu")
        .w(200.0)
        .padding(6.0)
        .gap(2.0)
        .radius(6.0)
        .fill(p.rail)
        .border(1.0, p.separator)
        .anchored(anchor, Side::Right, Align::Start, 8.0)
        .role("menu")
        .label("Actions")
        .modal(true, |s: &mut State| s.close_context())
        .modal_secondary_repost(true)
        .child(
            text(title)
                .font(LABEL)
                .color(p.faint)
                .truncate()
                .mx(8.0)
                .my(4.0),
        )
        .child(
            entry("context-read", "Mark as read", p)
                .on_press(move |s: &mut State| s.mark_read(target)),
        );
    if mutable {
        menu = menu.child(
            entry("context-mute", if muted { "Unmute" } else { "Mute" }, p)
                .on_press(move |s: &mut State| s.toggle_mute(target)),
        );
    }
    if let (ContextTarget::Guild(guild), Some(current)) = (target, alerts) {
        for (level, key, label) in [
            (ALERT_ALL, "alerts-all", "All messages"),
            (ALERT_MENTIONS, "alerts-mentions", "Only mentions"),
            (ALERT_NOTHING, "alerts-nothing", "No notifications"),
        ] {
            let label = if level == current {
                format!("✓ {label}")
            } else {
                format!("   {label}")
            };
            menu = menu.child(
                entry(key, &label, p).on_press(move |s: &mut State| s.set_alerts(guild, level)),
            );
        }
    }
    if let ContextTarget::Guild(guild) = target {
        let confirming = client.confirm_leave == Some(guild);
        menu = menu.child(
            entry(
                "context-leave",
                if confirming {
                    "Click again to leave"
                } else {
                    "Leave server"
                },
                p,
            )
            .on_press(move |s: &mut State| s.leave_guild(guild)),
        );
    }
    Some(menu)
}
