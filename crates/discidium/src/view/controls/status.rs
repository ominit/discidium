use discidium_core::model::Status;
use rune::{El, el, icon, row, text};

use crate::format::status_label;
use crate::icons;
use crate::palette::{BADGE, Palette};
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

const DEVICE: f32 = 13.0;
const DEVICE_GAP: f32 = 3.0;
const DEVICE_COUNT: f32 = 15.0;

pub(in crate::view) fn minimum_device_room(platforms: &Platforms) -> f32 {
    match platforms.iter().count() {
        0 => 0.0,
        1 => DEVICE,
        2 => DEVICE + DEVICE_GAP + DEVICE,
        _ => DEVICE + DEVICE_GAP + DEVICE_COUNT,
    }
}

pub(in crate::view) fn platform_badges(
    enabled: bool,
    platforms: &Platforms,
    p: &Palette,
) -> Option<El> {
    platform_badges_within(enabled, platforms, f32::INFINITY, p)
}

pub(in crate::view) fn platform_badges_within(
    enabled: bool,
    platforms: &Platforms,
    room: f32,
    p: &Palette,
) -> Option<El> {
    if !enabled || room < DEVICE {
        return None;
    }
    let mut devices: Vec<_> = platforms
        .iter()
        .map(|(platform, status)| {
            let (name, glyph) = match platform {
                Platform::Desktop => ("Desktop", &icons::DESKTOP),
                Platform::Mobile => ("Mobile", &icons::MOBILE),
                Platform::Web => ("Web", &icons::WEB),
                Platform::Console => ("Console", &icons::CONSOLE),
            };
            (glyph, status, format!("{name}: {}", status_label(status)))
        })
        .collect();
    let width = |count: usize| count as f32 * (DEVICE + DEVICE_GAP) - DEVICE_GAP;
    let with_count = |shown: usize| width(shown) + DEVICE_GAP + DEVICE_COUNT;
    let shown = if width(devices.len()) <= room {
        devices.len()
    } else {
        (1..devices.len())
            .rev()
            .find(|shown| with_count(*shown) <= room)
            .unwrap_or(1)
    };
    let hidden: Vec<_> = devices
        .split_off(shown)
        .into_iter()
        .map(|(.., label)| label)
        .collect();
    let mut count = None;
    if !hidden.is_empty() {
        let rest = hidden.join(", ");
        if with_count(shown) <= room {
            count = Some(
                el().w(DEVICE_COUNT)
                    .role("img")
                    .label(rest.clone())
                    .help(rest)
                    .child(
                        text(format!("+{}", hidden.len()))
                            .font(BADGE)
                            .color(p.muted),
                    ),
            );
        } else if let Some((.., label)) = devices.last_mut() {
            *label = format!("{label}, {rest}");
        }
    }
    (!devices.is_empty()).then(|| {
        row()
            .gap(DEVICE_GAP)
            .center_y()
            .children(devices.into_iter().map(|(glyph, status, label)| {
                icon(glyph, DEVICE)
                    .color(p.status(status))
                    .role("img")
                    .label(label.clone())
                    .help(label)
            }))
            .children(count)
    })
}
