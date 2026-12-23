use discidium_core::SearchScope;
use rune::{Cursor, El, ScrollSpec, col, row, text};

use super::controls::{empty, panel_header, section, spinner};
use super::message::small_rendered;
use crate::icons;
use crate::images::Images;
use crate::palette::{NAME, Palette, TIME};
use crate::state::State;
use crate::state::search::{Search, SearchHit, SearchResults};

fn hit(item: &SearchHit, images: &Images, p: &Palette) -> El {
    let (id, channel) = (item.id, item.channel);
    col()
        .key(format!("search-hit-{id}"))
        .w_full()
        .padding(12.0)
        .gap(4.0)
        .radius(8.0)
        .fill(p.card)
        .border(1.0, p.separator)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("Jump to {}'s message", item.author))
        .on_press(move |s: &mut State| s.open_search_hit(channel, id))
        .child(section(&item.place, p))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    text(item.author.as_str()).font(NAME).color(
                        item.author_color
                            .and_then(super::discord_color)
                            .unwrap_or(p.heading),
                    ),
                )
                .child(text(item.time.as_str()).font(TIME).color(p.faint)),
        )
        .child(small_rendered(&item.content, images, p))
}

pub fn view(search: &Search, images: &Images, p: &Palette) -> El {
    let mentions = search.scope == SearchScope::Mentions;
    let title = match &search.results {
        _ if mentions => "Recent mentions".to_owned(),
        SearchResults::Found { total, .. } => {
            format!("{total} result{}", if *total == 1 { "" } else { "s" })
        }
        SearchResults::Loading | SearchResults::Failed(_) => "Search".to_owned(),
    };
    let panel = col()
        .key("search-panel")
        .w(380.0)
        .h_full()
        .min_h(0.0)
        .fill(p.sidebar)
        .border_sides([0.0, 0.0, 0.0, 1.0], p.separator)
        .child(panel_header(
            &title,
            "search-close",
            "Close search",
            p,
            |s: &mut State| s.close_search(),
        ));
    panel.child(match &search.results {
        SearchResults::Loading => col().w_full().grow(1.0).center().child(spinner(24.0, p)),
        SearchResults::Failed(error) => empty(&icons::ALERT, "Search didn't work", error, p),
        SearchResults::Found { hits, .. } if hits.is_empty() => {
            if mentions {
                empty(
                    &icons::INBOX,
                    "No recent mentions",
                    "Messages that mention you show up here.",
                    p,
                )
            } else {
                empty(
                    &icons::SEARCH,
                    "No results",
                    &format!("Nothing matches \"{}\".", search.query),
                    p,
                )
            }
        }
        SearchResults::Found { hits, .. } => col()
            .key("search-results")
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .padding(12.0)
            .gap(8.0)
            .scroll(ScrollSpec::default())
            .children(hits.iter().map(|item| hit(item, images, p))),
    })
}
