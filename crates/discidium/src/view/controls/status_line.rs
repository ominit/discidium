use rune::{Color, El, TextStyle, icon, row, text};

use crate::icons;
use crate::snapshot::StatusLine;

const GLYPH: f32 = 14.0;

pub(in crate::view) fn status_line(
    line: &StatusLine,
    font: TextStyle,
    color: Color,
    accent: Color,
) -> El {
    let words = |words: &str| text(words).font(font).color(color);
    let (emoji, glyph, name) = match line {
        StatusLine::Words(line) => return words(line).truncate().shrink().min_w(0.0),
        StatusLine::Song { emoji, name } => (emoji.as_deref(), &icons::MUSIC, name),
        StatusLine::Game { emoji, name } => (emoji.as_deref(), &icons::GAMEPAD_SOLID, name),
    };
    row()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .center_y()
        .role("text")
        .label(line.label())
        .children(emoji.map(|emoji| words(emoji).role("none")))
        .child(icon(glyph, GLYPH).color(accent))
        .child(words(name).truncate().shrink().min_w(0.0).role("none"))
}
