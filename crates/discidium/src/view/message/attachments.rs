use discidium_core::model::MessageId;
use rune::{Color, Cursor, El, GridTrack, SurfaceFit, Tx, col, el, icon, row, text};

use super::{RowView, play_badge, preview_size};
use crate::icons;
use crate::palette::{BODY, LABEL, Palette, TIME};
use crate::snapshot::{AttachmentItem, MessageItem};
use crate::state::State;
use crate::state::listening::Playable;
use crate::view::{controls::open_url, sound};

const GAP: f32 = 4.0;
const TRACK: GridTrack = GridTrack::new(0.0, 1.0);

pub(super) fn items(
    message: &MessageItem,
    view: &RowView<'_>,
    p: &Palette,
) -> impl Iterator<Item = El> {
    let files = message.attachments.iter().enumerate();
    let images = files.clone().filter(|(_, item)| item.full.is_some());
    let count = images.clone().count();
    let mut gallery = (count > 1).then(|| {
        grid(
            count,
            images.map(|(index, item)| attachment(message.id, index, item, true, view, p)),
        )
    });
    files.filter_map(move |(index, item)| {
        if count > 1 && item.full.is_some() {
            gallery.take()
        } else {
            Some(attachment(message.id, index, item, false, view, p))
        }
    })
}

fn grid(count: usize, mut tiles: impl Iterator<Item = El>) -> El {
    let mut gallery = col().w_full().max_w(520.0).gap(GAP).clip_rounded(10.0);
    if count == 3 {
        let trio = el()
            .w_full()
            .aspect_ratio(1.5)
            .gap(GAP)
            .grid_columns(&[TRACK; 3])
            .grid_rows(&[TRACK; 2])
            .children(tiles.enumerate().map(|(index, tile)| match index {
                0 => tile.grid_place(0, 2, 0, 2),
                _ => tile.grid_place(2, 1, index - 1, 1),
            }));
        return gallery.child(trio);
    }
    let mut remaining = count;
    let aspect = if count > 6 { 4.0 / 3.0 } else { 1.0 };
    while remaining >= 2 {
        let (tracks, ratio): (&[GridTrack], f32) = if remaining.is_multiple_of(3) {
            (&[TRACK; 3], 3.0)
        } else {
            (&[TRACK; 2], 2.0)
        };
        let strip = el()
            .w_full()
            .aspect_ratio(ratio * aspect)
            .gap(GAP)
            .grid_columns(tracks)
            .grid_rows(&[TRACK])
            .children(tiles.by_ref().take(tracks.len()));
        gallery = gallery.child(strip);
        remaining -= tracks.len();
    }
    gallery
}

fn file_card(attachment: &AttachmentItem, p: &Palette) -> El {
    row()
        .w_full()
        .max_w(420.0)
        .padding(12.0)
        .gap(12.0)
        .center_y()
        .radius(10.0)
        .fill(p.card)
        .border(1.0, p.separator)
        .child(icon(&icons::FILE, 28.0).color(p.muted))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(attachment.name.as_str())
                        .font(BODY)
                        .color(if attachment.url.is_empty() {
                            p.text
                        } else {
                            p.link
                        })
                        .truncate_middle(),
                )
                .child(text(attachment.size.as_str()).font(TIME).color(p.faint)),
        )
        .children((!attachment.url.is_empty()).then(|| icon(&icons::EXTERNAL, 18.0).color(p.faint)))
}

fn attachment(
    id: MessageId,
    index: usize,
    attachment: &AttachmentItem,
    tiled: bool,
    view: &RowView<'_>,
    p: &Palette,
) -> El {
    let key = format!("file-{id}-{index}");
    let frame = if tiled {
        el().w_full().h_full().min_w(0.0).min_h(0.0).radius(3.0)
    } else if let Some(preview) = &attachment.preview {
        let width = preview_size(preview.width);
        let height = preview_size(preview.height);
        el().w_full()
            .max_w(width)
            .aspect_ratio(width / height)
            .radius(8.0)
    } else {
        el().w_full().max_w(220.0).h(64.0).radius(10.0)
    };
    if attachment.spoiler && !view.revealed {
        return frame
            .key(key)
            .fill(p.card)
            .clip_rounded(if tiled { 3.0 } else { 8.0 })
            .center()
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Show spoiler")
            .on_press(move |s: &mut State| s.reveal_spoilers(id))
            .child(
                row()
                    .h(28.0)
                    .px(12.0)
                    .center()
                    .radius(14.0)
                    .fill(p.scrim)
                    .child(text("Spoiler").font(LABEL).color(Color::WHITE)),
            );
    }
    if let Some(sound) = &attachment.sound {
        let what = Playable {
            message: id,
            index,
            url: attachment.url.clone(),
            name: attachment.name.clone(),
        };
        return sound::player(&what, attachment, sound, view.sound, p);
    }
    let item = if let Some(preview) = &attachment.preview {
        let fit = if tiled {
            SurfaceFit::Fill
        } else {
            SurfaceFit::Fit
        };
        let frame = match view.images.get(&preview.url) {
            Some(image) => frame.pixels_fit(image.pixels(), fit),
            None => frame.fill(p.card),
        };
        if attachment.video {
            frame.center().child(play_badge(56.0, p))
        } else {
            frame
        }
    } else {
        file_card(attachment, p)
    };
    if attachment.url.is_empty() {
        return item.key(key);
    }
    let url = attachment.url.clone();
    let viewable = attachment.full.is_some();
    item.key(key)
        .cursor(Cursor::Pointer)
        .role("link")
        .label(format!("Open {}", attachment.name))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if viewable {
                s.open_lightbox(id, index);
            } else {
                open_url(&url, tx);
            }
        })
}
