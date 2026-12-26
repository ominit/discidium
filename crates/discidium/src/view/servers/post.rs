use rune::{El, Tx, col, row};

use super::{Area, area, card, choice, footer, framed, heading, input, labeled, problem};
use crate::palette::Palette;
use crate::snapshot::tag_label;
use crate::state::posts::{MOST_TAGS, PostDialog};
use crate::state::servers::Field;
use crate::state::{ClientScreen, State};
use crate::view::composer::staged_files;
use crate::view::controls::{Tone, button};

fn tags(post: &PostDialog, client: &ClientScreen, p: &Palette) -> Option<El> {
    let cache = client.session.cache();
    let known = cache.usable_tags(cache.channel(post.forum)?);
    if known.is_empty() {
        return None;
    }
    let choices = row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .children(known.into_iter().map(|tag| {
            let id = tag.id;
            choice(
                format!("post-tag-{id}"),
                &tag_label(tag),
                post.tags.contains(&id),
                p,
            )
            .role("checkbox")
            .on_press(move |s: &mut State| s.toggle_tag(id))
        }));
    drop(cache);
    Some(labeled(&format!("Tags, up to {MOST_TAGS}"), choices, p))
}

pub(super) fn view(post: &PostDialog, s: &State, client: &ClientScreen, p: &Palette) -> El {
    let can_attach = client
        .snapshot
        .channel
        .as_ref()
        .is_some_and(|channel| channel.can_attach);
    let message = area(
        &Area {
            edit: &post.body,
            key: "post-body",
            label: "Message",
            placeholder: "Write the first message",
            field: Field::PostBody,
            rows: (4, 10),
        },
        p,
    );
    let body = card()
        .w(560.0)
        .child(heading("New post", p))
        .child(labeled(
            "Title",
            input(
                &post.title,
                "post-title",
                "Title",
                "What's it about?",
                Field::PostTitle,
                p,
            ),
            p,
        ))
        .child(labeled("Message", message, p))
        .children(tags(post, client, p))
        .child(
            col()
                .w_full()
                .gap(8.0)
                .children(staged_files(s, &post.files, p))
                .children(can_attach.then(|| {
                    row().key("post-attach-line").child(
                        button("post-attach", "Attach files", Tone::Secondary, p)
                            .on_press(|s: &mut State, tx: &mut Tx| s.choose_files(tx)),
                    )
                })),
        )
        .children(problem(client, p))
        .child(footer(client, "Post", Tone::Primary, p, |s| {
            s.submit_post()
        }));
    framed("New post", body, p)
}
