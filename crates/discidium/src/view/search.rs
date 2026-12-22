use discidium_core::SearchScope;
use rune::{Cursor, El, ScrollSpec, col, el, row, text};

use super::message::small_rendered;
use crate::palette::{LABEL, NAME, Palette, SMALL, TITLE};
use crate::state::State;
use crate::state::search::{Search, SearchHit, SearchResults};

fn hit(item: &SearchHit, p: &Palette) -> El {
    let (id, channel) = (item.id, item.channel);
    col()
        .key(format!("search-hit-{id}"))
        .w_full()
        .padding(10.0)
        .gap(4.0)
        .radius(6.0)
        .fill(p.chat)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("Jump to {}'s message", item.author))
        .on_press(move |s: &mut State| s.open_search_hit(channel, id))
        .child(text(item.place.as_str()).font(LABEL).color(p.faint))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    text(item.author.as_str()).font(NAME).color(
                        item.author_color
                            .and_then(super::discord_color)
                            .unwrap_or(p.text),
                    ),
                )
                .child(text(item.time.as_str()).font(SMALL).color(p.faint)),
        )
        .child(small_rendered(&item.content, p))
}

pub fn view(search: &Search, p: &Palette) -> El {
    let mentions = search.scope == SearchScope::Mentions;
    let title = match &search.results {
        _ if mentions => "Recent mentions".to_owned(),
        SearchResults::Found { total, .. } => {
            format!("{total} result{}", if *total == 1 { "" } else { "s" })
        }
        SearchResults::Loading | SearchResults::Failed(_) => "Search".to_owned(),
    };
    let list = col()
        .key("search-results")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .padding(12.0)
        .gap(8.0)
        .scroll(ScrollSpec::default());
    let list = match &search.results {
        SearchResults::Loading => list.child(
            text(if mentions {
                "Loading..."
            } else {
                "Searching..."
            })
            .font(SMALL)
            .color(p.muted),
        ),
        SearchResults::Failed(error) => {
            list.child(text(error.as_str()).font(SMALL).color(p.danger).wrap())
        }
        SearchResults::Found { hits, .. } if hits.is_empty() => list.child(
            text(if mentions {
                "Nobody has mentioned you recently.".to_owned()
            } else {
                format!("Nothing matches \"{}\".", search.query)
            })
            .font(SMALL)
            .color(p.muted)
            .wrap(),
        ),
        SearchResults::Found { hits, .. } => list.children(hits.iter().map(|item| hit(item, p))),
    };
    col()
        .key("search-panel")
        .w(320.0)
        .h_full()
        .min_h(0.0)
        .fill(p.sidebar)
        .child(
            row()
                .w_full()
                .h(48.0)
                .px(16.0)
                .center_y()
                .justify_between()
                .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
                .child(text(title).font(TITLE).color(p.text))
                .child(
                    el().key("search-close")
                        .size(24.0, 24.0)
                        .radius(12.0)
                        .center()
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label("Close search")
                        .on_press(|s: &mut State| s.close_search())
                        .child(text("✕").font(SMALL).color(p.muted)),
                ),
        )
        .child(list)
}
