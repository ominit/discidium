use rune::{Cursor, El, ScrollSpec, col, row, text};

use crate::palette::{BODY, NAME, Palette, SMALL};
use crate::snapshot::{Forum, PostItem};
use crate::state::State;

fn post(item: &PostItem, p: &Palette) -> El {
    let id = item.id;
    let mut details = row().gap(12.0).center_y();
    if let Some(author) = &item.author {
        details = details.child(text(author.as_str()).font(SMALL).color(p.muted));
    }
    details = details
        .child(
            text(format!(
                "{} message{}",
                item.replies,
                if item.replies == 1 { "" } else { "s" }
            ))
            .font(SMALL)
            .color(p.faint),
        )
        .child(text(item.activity.as_str()).font(SMALL).color(p.faint));
    col()
        .key(format!("post-{id}"))
        .w_full()
        .padding(14.0)
        .gap(6.0)
        .radius(8.0)
        .fill(p.sidebar)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(item.title.clone())
        .focusable(true)
        .on_press(move |s: &mut State| s.select_channel(id))
        .child(
            text(item.title.as_str())
                .font(NAME)
                .color(if item.unread { p.text } else { p.muted })
                .wrap(),
        )
        .child(details)
}

pub fn view(forum: &Forum, p: &Palette) -> El {
    let list = col()
        .key("forum-posts")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .padding(16.0)
        .gap(8.0)
        .scroll(ScrollSpec::default());
    if !forum.loaded {
        return list.child(text("Loading posts...").font(BODY).color(p.muted));
    }
    if forum.posts.is_empty() {
        return list.child(text("No posts yet.").font(BODY).color(p.muted));
    }
    list.children(forum.posts.iter().map(|item| post(item, p)))
}
