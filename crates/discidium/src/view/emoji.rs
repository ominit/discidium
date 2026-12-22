use std::borrow::Cow;

use rune::{Cursor, El, GrowthSpec, ScrollSpec, Tx, col, el, row, text, text_input};

use super::palette;
use crate::emoji::{COLUMNS, Choice, Panel, Row};
use crate::images::Images;
use crate::palette::{BODY, LABEL, Palette, SMALL};
use crate::state::State;

const CELL: f32 = 36.0;
const PADDING: f32 = 12.0;

pub(super) fn view(panel: &Panel, p: &Palette) -> El {
    let count = panel.rows.len();
    let width = CELL * f32::from(u8::try_from(COLUMNS).unwrap_or(u8::MAX)) + 2.0 * PADDING;
    let search = text_input(&panel.query, BODY)
        .single_line()
        .key("emoji-search")
        .label("Search emoji")
        .placeholder("Search emoji", p.faint)
        .color(p.text)
        .w_full()
        .padding(8.0)
        .radius(4.0)
        .fill(p.rail)
        .on_edit(|s: &mut State| s.emoji_field())
        .on_input_key(|s: &mut State, event: &rune::KeyEvent, _tx: &mut Tx| s.shortcut(event))
        .on_submit(|s: &mut State, _tx| s.pick_emoji(None));
    let body = if count == 0 {
        col()
            .w_full()
            .h(260.0)
            .center()
            .child(text("No emoji with that name.").font(SMALL).color(p.muted))
    } else {
        col()
            .key("emoji-grid")
            .w_full()
            .h(260.0)
            .scroll(ScrollSpec::default())
            .child(
                col()
                    .key("emoji-rows")
                    .w_full()
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        count,
                        CELL,
                        |_s: &State, index| Cow::Owned(format!("emoji-row-{index}")),
                        grid_row,
                    )
                    .virtual_rows_version(panel.query.text.clone()),
            )
    };
    col()
        .key("emoji-panel")
        .w(width)
        .self_end()
        .mb(8.0)
        .padding(PADDING)
        .gap(8.0)
        .radius(8.0)
        .fill(p.sidebar)
        .child(search)
        .child(body)
}

fn grid_row(s: &State, index: usize) -> El {
    let p = palette();
    let Some(line) = s
        .client()
        .and_then(|client| client.emoji.as_ref())
        .and_then(|panel| panel.rows.get(index))
    else {
        return el();
    };
    match line {
        Row::Heading(title) => row()
            .h(CELL)
            .center_y()
            .child(text(title.as_str()).font(LABEL).color(p.muted)),
        Row::Choices(choices) => row()
            .h(CELL)
            .children(choices.iter().map(|choice| cell(choice, &s.images, p))),
    }
}

fn cell(choice: &Choice, images: &Images, p: &Palette) -> El {
    let tag = choice.tag.clone();
    let face = match choice.image.as_deref() {
        None => text(choice.tag.as_str())
            .font(rune::tok::TextStyle::new(22.0, 400.0))
            .color(p.text),
        Some(url) => images.get(url).map_or_else(
            || el().size(24.0, 24.0).radius(4.0).fill(p.input),
            |image| el().size(24.0, 24.0).pixels(image.pixels()),
        ),
    };
    let wanted = choice.image.clone();
    let cell = el()
        .key(format!("emoji-{}", choice.tag))
        .size(CELL, CELL)
        .center()
        .radius(4.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!(":{}:", choice.name))
        .on_press(move |s: &mut State| s.pick_emoji(Some(tag.clone())))
        .child(face);
    match wanted {
        Some(url) => cell.on_visible(move |s: &mut State, visible, _tx| {
            if visible {
                s.images.request(&url, 48.0);
            }
        }),
        None => cell,
    }
}
