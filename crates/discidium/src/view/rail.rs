use rune::{Color, Cursor, El, ScrollSpec, Tx, col, el, row, text};

use super::{avatar_color, badge};
use crate::palette::{LABEL, Palette};
use crate::snapshot::Snapshot;
use crate::state::State;

struct Item<'a> {
    key: String,
    label: &'a str,
    initials: &'a str,
    fill: Color,
    selected: bool,
    unread: bool,
    mentions: u32,
}

fn item(item: Item<'_>, p: &Palette, press: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let marker = if item.selected {
        Some(40.0)
    } else if item.unread {
        Some(8.0)
    } else {
        None
    };
    let button = el()
        .key(item.key)
        .size(48.0, 48.0)
        .radius(if item.selected { 16.0 } else { 24.0 })
        .fill(if item.selected { p.accent } else { item.fill })
        .hover(p.hover)
        .center()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(item.label.to_owned())
        .focusable(true)
        .on_press_tx(press)
        .child(text(item.initials).font(LABEL).color(p.text));
    let mut slot = row().w(72.0).h(48.0).center().child(button);
    if let Some(height) = marker {
        slot = slot.child(
            el().size(4.0, height)
                .radius(2.0)
                .fill(p.text)
                .absolute(0.0, (48.0 - height) / 2.0),
        );
    }
    if item.mentions > 0 {
        slot = slot.child(badge(item.mentions, p).absolute(44.0, 32.0));
    }
    slot
}

pub fn view(snapshot: &Snapshot, p: &Palette) -> El {
    let home = item(
        Item {
            key: "home".to_owned(),
            label: "Direct messages",
            initials: "DM",
            fill: p.sidebar,
            selected: snapshot.home_selected,
            unread: false,
            mentions: snapshot.home_mentions,
        },
        p,
        |s: &mut State, _tx: &mut Tx| s.select_home(),
    );
    let guilds = snapshot.guilds.iter().map(|guild| {
        let id = guild.id;
        item(
            Item {
                key: format!("guild-{id}"),
                label: &guild.name,
                initials: &guild.initials,
                fill: avatar_color(id.get()).mix(p.sidebar, 0.6),
                selected: guild.selected,
                unread: guild.unread,
                mentions: guild.mentions,
            },
            p,
            move |s: &mut State, _tx: &mut Tx| s.select_guild(id),
        )
    });
    col()
        .key("rail")
        .w(72.0)
        .h_full()
        .min_h(0.0)
        .fill(p.rail)
        .child(
            col()
                .key("rail-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .py(12.0)
                .gap(8.0)
                .items_center()
                .scroll(ScrollSpec::default())
                .child(home)
                .child(el().size(32.0, 2.0).radius(1.0).fill(p.sidebar))
                .children(guilds),
        )
}
