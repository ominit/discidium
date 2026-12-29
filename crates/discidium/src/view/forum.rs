use discidium_core::model::ChannelId;
use rune::{Cursor, El, ScrollSpec, col, el, icon, row, text};

use super::controls::{Tone, button, empty, list_failure, spinner, tag, with_scroll_bar};
use crate::icons;
use crate::palette::{Palette, SMALL, TITLE};
use crate::snapshot::{Forum, ListStatus, PostItem};
use crate::state::State;

fn post(item: &PostItem, p: &Palette) -> El {
    let id = item.id;
    let mut details = row().gap(6.0).center_y();
    if let Some(author) = &item.author {
        details = details.child(text(author.as_str()).font(SMALL).color(p.muted).mr(8.0));
    }
    details = details
        .child(icon(&icons::CHAT, 14.0).color(p.faint))
        .child(
            text(format!(
                "{} message{}",
                item.replies,
                if item.replies == 1 { "" } else { "s" }
            ))
            .font(SMALL)
            .color(p.faint)
            .mr(8.0),
        )
        .child(text(item.activity.as_str()).font(SMALL).color(p.faint));
    let card = row()
        .key(format!("post-{id}"))
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .center_y()
        .radius(10.0)
        .fill(p.card)
        .border(1.0, p.separator)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(item.title.clone())
        .focusable(true)
        .on_press(move |s: &mut State| s.select_channel(id))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(4.0)
                .child(
                    text(item.title.as_str())
                        .font(TITLE)
                        .color(if item.unread { p.heading } else { p.muted })
                        .wrap_anywhere(),
                )
                .children((!item.tags.is_empty()).then(|| {
                    row()
                        .w_full()
                        .gap(4.0)
                        .flex_wrap()
                        .children(item.tags.iter().map(|name| tag(name, p.covered)))
                }))
                .child(details),
        )
        .children(
            item.unread
                .then(|| el().size(8.0, 8.0).radius(4.0).fill(p.heading)),
        );
    super::prefetch(card, super::Destination::Chat(id))
}

pub fn view(channel: ChannelId, forum: &Forum, online: bool, p: &Palette) -> El {
    let start = forum.can_post.then(|| {
        row().w_full().px(16.0).pt(16.0).child(
            button("new-post", "New post", Tone::Primary, p)
                .on_press(move |s: &mut State| s.new_post(channel)),
        )
    });
    let mut pane = col().w_full().grow(1.0).shrink().min_h(0.0).children(start);
    let posts = &forum.posts;
    if online && posts.status == ListStatus::Failed {
        let cached = !posts.rows.is_empty();
        pane = pane.child(list_failure(
            "retry-forum",
            "Forum posts didn't load",
            cached,
            State::reload_history,
            p,
        ));
        if !cached {
            return pane;
        }
    }
    pane.child(post_list(forum, p))
}

fn post_list(forum: &Forum, p: &Palette) -> El {
    if forum.posts.rows.is_empty() {
        if forum.posts.status == ListStatus::Loading {
            return col().w_full().grow(1.0).center().child(spinner(28.0, p));
        }
        return empty(
            &icons::FORUM,
            "No posts yet",
            "Posts in this forum show up here.",
            p,
        )
        .key("forum-empty");
    }
    let posts = col()
        .key("forum-posts")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .padding(16.0)
        .gap(8.0)
        .scroll(ScrollSpec::default())
        .children(forum.posts.rows.iter().map(|item| post(item, p)));
    with_scroll_bar(posts, p)
}
