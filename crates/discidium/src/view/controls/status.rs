use discidium_core::model::Status;
use rune::{El, icon};

use crate::icons;
use crate::palette::Palette;

pub(in crate::view) fn status_glyph(status: Status, size: f32, p: &Palette) -> El {
    let glyph = match status {
        Status::Online => &icons::STATUS_ONLINE,
        Status::Idle => &icons::STATUS_IDLE,
        Status::Dnd => &icons::STATUS_DND,
        Status::Invisible | Status::Offline | Status::Unknown => &icons::STATUS_INVISIBLE,
    };
    icon(glyph, size).color(p.status(status))
}
