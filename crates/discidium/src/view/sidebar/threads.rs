use std::time::Duration;

use rune::{Align, Cursor, El, ScrollSpec, Side, Tx, col, el, icon, row, text};

use crate::icons;
use crate::images::{AVATAR_PT, Images};
use crate::palette::{DETAIL_STRONG, ENTRY, NAME, Palette, SMALL};
use crate::snapshot::{ChannelItem, ChannelLook};
use crate::state::threads::{Thread, ThreadList};
use crate::state::{State, unix_ms};
use crate::view::controls::{dialog, icon_button, popover, with_scroll_bar};
use crate::view::{ROOT, avatar};

const SETTLE: Duration = Duration::from_millis(180);
const GRACE: Duration = Duration::from_millis(260);

pub(super) fn track(entry: El, item: &ChannelItem) -> El {
    if !item.openable || !matches!(item.look, ChannelLook::Text | ChannelLook::Announcement) {
        return entry;
    }
    let id = item.id;
    col()
        .key(format!("thread-parent-{id}"))
        .w_full()
        .hover_delays(SETTLE, GRACE)
        .on_hover_change(move |s: &mut State, inside, tx: &mut Tx| {
            let parent = |s: &State| s.client()?.threads.as_ref().map(|list| list.parent);
            let before = parent(s);
            s.hover_thread_parent(id, inside);
            if before == parent(s) {
                tx.live_only();
            }
        })
        .child(entry)
}

fn thread_row(thread: &Thread, now: u64, images: &Images, p: &Palette) -> El {
    let id = thread.id;
    let age = crate::format::ago(thread.active_ms, now);
    let url = thread.starter.as_ref().and_then(|user| user.avatar.clone());
    let picture = match &thread.starter {
        Some(user) => avatar(
            &user.initials,
            user.id.get(),
            22.0,
            url.as_deref().and_then(|url| images.get(url)),
        ),
        None => el()
            .size(22.0, 22.0)
            .center()
            .child(icon(&icons::THREAD, 18.0).color(p.muted)),
    };
    row()
        .key(format!("active-thread-{id}"))
        .on_visible(move |s: &mut State, visible, tx| {
            tx.live_only();
            if visible && let Some(url) = &url {
                s.images.request(url, AVATAR_PT);
            }
        })
        .w_full()
        .h(36.0)
        .px(8.0)
        .gap(7.0)
        .center_y()
        .radius(6.0)
        .hover(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("{}, {age}", thread.name))
        .focusable(true)
        .on_press(move |s: &mut State| s.select_channel(id))
        .child(picture)
        .child(
            text(thread.name.as_str())
                .font(ENTRY)
                .color(p.heading)
                .truncate()
                .help_when_truncated(thread.name.clone())
                .shrink()
                .min_w(0.0),
        )
        .child(el().size(3.0, 3.0).radius(1.5).fill(p.muted))
        .child(text(age).font(SMALL).color(p.muted))
}

fn all(list: &ThreadList, rows: El, p: &Palette) -> El {
    let title = format!("Active threads in #{}", list.channel);
    let header = row()
        .w_full()
        .h(48.0)
        .pl(16.0)
        .pr(8.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .child(
            text(title.as_str())
                .font(NAME)
                .color(p.heading)
                .truncate()
                .help_when_truncated(title.clone())
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            icon_button("threads-close", "Close", &icons::CLOSE, 32.0, p)
                .on_press(State::close_threads),
        );
    let card = col()
        .w_full()
        .max_w(480.0)
        .shrink()
        .min_h(0.0)
        .child(header)
        .child(with_scroll_bar(rows.max_h(396.0).padding(8.0), p));
    dialog("all-threads", &title, p, State::close_threads, card)
}

pub(in crate::view) fn view(list: &ThreadList, images: &Images, p: &Palette) -> El {
    let now = unix_ms();
    let rows = col()
        .key("active-threads")
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .children(
            list.rows
                .iter()
                .map(|thread| thread_row(thread, now, images, p)),
        );
    if list.all {
        return all(list, rows, p);
    }
    let parent = list.parent;
    let card = popover("thread-preview", p)
        .w_full()
        .shrink()
        .min_h(0.0)
        .padding(8.0)
        .on_background_press(|_s: &mut State| {})
        .child(
            text("More active threads")
                .font(DETAIL_STRONG)
                .color(p.heading)
                .px(8.0)
                .py(6.0),
        )
        .child(rows)
        .child(
            row()
                .key("threads-see-all")
                .w_full()
                .h(36.0)
                .px(8.0)
                .gap(7.0)
                .center_y()
                .radius(6.0)
                .hover(p.selected)
                .cursor(Cursor::Pointer)
                .role("button")
                .label("See all")
                .focusable(true)
                .child(
                    el().size(22.0, 22.0)
                        .center()
                        .child(icon(&icons::THREAD, 18.0).color(p.muted)),
                )
                .child(text("See all").font(ENTRY).color(p.heading))
                .on_press(State::show_all_threads),
        );
    col()
        .key(format!("thread-bridge-{parent}"))
        .w(320.0)
        .pl(16.0)
        .anchored_fit(format!("channel-{parent}"), Side::Right, Align::Start, 0.0)
        .anchored_in(ROOT)
        .hover_delays(Duration::ZERO, GRACE)
        .on_hover_change(move |s: &mut State, inside, _tx: &mut Tx| {
            s.hover_thread_list(parent, inside);
        })
        .child(card)
}
