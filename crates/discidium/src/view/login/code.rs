use qrcodegen::QrCode;
use rune::{Color, Cursor, El, col, el, row, text};

use crate::palette::{BODY, NAME, Palette, SMALL, TITLE};
use crate::state::{CodeLogin, CodeStage, State};

const TILE: f32 = 200.0;
const QUIET_MODULES: i32 = 3;
const SCAN_HINT: &str = "In the Discord app, open your settings and choose Scan QR Code.";
const HINT: f32 = 54.0;
const REASON_LINES: usize = 6;

pub fn view(code: &CodeLogin, p: &Palette) -> El {
    let tile = col()
        .key("login-code")
        .size(TILE, TILE)
        .center()
        .radius(8.0);
    let (tile, hint) = match &code.stage {
        CodeStage::Loading => (
            tile.fill(p.input)
                .child(text("Getting a code").font(BODY).color(p.muted)),
            SCAN_HINT,
        ),
        CodeStage::Ready(qr) => (
            tile.fill(Color::WHITE)
                .role("image")
                .label("Login code")
                .child(modules(qr, p.rail)),
            SCAN_HINT,
        ),
        CodeStage::Scanned { username } => (
            tile.fill(p.input)
                .child(text(username.as_str()).font(TITLE).color(p.text).wrap()),
            "Approve the login on your phone.",
        ),
        CodeStage::Stopped(reason) => (
            tile.fill(p.input)
                .padding(16.0)
                .gap(12.0)
                .child(
                    text(reason.as_str())
                        .key("login-code-stopped")
                        .font(SMALL)
                        .color(p.text)
                        .wrap()
                        .max_lines(REASON_LINES)
                        .help(reason.clone()),
                )
                .child(new_code(p)),
            "",
        ),
    };
    col()
        .w(TILE)
        .gap(12.0)
        .child(
            text("Log in with your phone")
                .font(TITLE)
                .color(p.text)
                .wrap(),
        )
        .child(tile)
        .child(
            text(hint)
                .key("login-code-hint")
                .font(SMALL)
                .color(p.muted)
                .wrap()
                .min_h(HINT),
        )
}

fn new_code(p: &Palette) -> El {
    row()
        .key("new-code")
        .h(36.0)
        .px(16.0)
        .center()
        .radius(6.0)
        .fill(p.accent)
        .hover(p.hover)
        .press(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Get a new code")
        .focusable(true)
        .on_press(|s: &mut State| s.request_code())
        .child(text("Get a new code").font(NAME).color(Color::WHITE))
}

fn modules(qr: &QrCode, dark: Color) -> El {
    let count = u16::try_from(qr.size() + 2 * QUIET_MODULES).unwrap_or(u16::MAX);
    let module = (TILE / f32::from(count)).floor();
    let mut grid = col();
    for y in 0..qr.size() {
        let mut line = row();
        for (is_dark, length) in runs(qr, y) {
            let run = el().size(module * f32::from(length), module);
            line = line.child(if is_dark { run.fill(dark) } else { run });
        }
        grid = grid.child(line);
    }
    grid
}

fn runs(qr: &QrCode, y: i32) -> Vec<(bool, u16)> {
    let mut runs: Vec<(bool, u16)> = Vec::new();
    for x in 0..qr.size() {
        let dark = qr.get_module(x, y);
        match runs.last_mut() {
            Some((last, length)) if *last == dark => *length += 1,
            _ => runs.push((dark, 1)),
        }
    }
    runs
}

#[cfg(test)]
mod tests;
