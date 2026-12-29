use discidium_core::model::Status;
use rune::{El, icon, row};

use crate::format::status_label;
use crate::icons;
use crate::palette::Palette;
use crate::snapshot::{Platform, Platforms};

pub(in crate::view) fn status_glyph(status: Status, size: f32, p: &Palette) -> El {
    let glyph = match status {
        Status::Online => &icons::STATUS_ONLINE,
        Status::Idle => &icons::STATUS_IDLE,
        Status::Dnd => &icons::STATUS_DND,
        Status::Invisible | Status::Offline | Status::Unknown => &icons::STATUS_INVISIBLE,
    };
    icon(glyph, size).color(p.status(status))
}

pub(in crate::view) fn platform_badges(
    enabled: bool,
    platforms: &Platforms,
    p: &Palette,
) -> Option<El> {
    if !enabled {
        return None;
    }
    let mut active = platforms.iter().peekable();
    active.peek()?;
    Some(
        row()
            .gap(3.0)
            .center_y()
            .children(active.map(|(platform, status)| {
                let (name, glyph) = match platform {
                    Platform::Desktop => ("Desktop", &icons::DESKTOP),
                    Platform::Mobile => ("Mobile", &icons::MOBILE),
                    Platform::Web => ("Web", &icons::WEB),
                    Platform::Console => ("Console", &icons::CONSOLE),
                };
                let label = format!("{name}: {}", status_label(status));
                icon(glyph, 13.0)
                    .color(p.status(status))
                    .role("img")
                    .label(label.clone())
                    .help(label)
            })),
    )
}
