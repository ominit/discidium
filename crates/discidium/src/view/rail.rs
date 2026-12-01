use rune::{Cursor, El, ScrollSpec, col, el, text};

use super::avatar_color;
use crate::palette::{LABEL, Palette};
use crate::snapshot::Snapshot;
use crate::state::State;

pub fn view(snapshot: &Snapshot, p: &Palette) -> El {
    let home = el()
        .key("home")
        .size(48.0, 48.0)
        .radius(if snapshot.home_selected { 16.0 } else { 24.0 })
        .fill(if snapshot.home_selected {
            p.accent
        } else {
            p.sidebar
        })
        .hover(p.hover)
        .center()
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Direct messages")
        .focusable(true)
        .on_press(|s: &mut State| s.select_home())
        .child(text("DM").font(LABEL).color(p.text));
    let guilds = snapshot.guilds.iter().map(|guild| {
        let id = guild.id;
        el().key(format!("guild-{id}"))
            .size(48.0, 48.0)
            .radius(if guild.selected { 16.0 } else { 24.0 })
            .fill(if guild.selected {
                p.accent
            } else {
                avatar_color(id.get()).mix(p.sidebar, 0.6)
            })
            .hover(p.hover)
            .center()
            .cursor(Cursor::Pointer)
            .role("button")
            .label(guild.name.clone())
            .focusable(true)
            .on_press(move |s: &mut State| s.select_guild(id))
            .child(text(guild.initials.as_str()).font(LABEL).color(p.text))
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
