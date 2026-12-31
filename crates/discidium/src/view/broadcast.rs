mod audio;
mod screen;

use rune::{Color, Cursor, El, Icon, ScrollSpec, SurfaceFit, col, el, icon, row, text};

use super::controls::{
    Tone, bare_button, button, dialog, note, panel_header, spinner, text_button, with_scroll_bar,
};
use crate::icons;
use crate::palette::{Palette, SMALL_STRONG};
use crate::state::State;
use crate::state::broadcast::{Kind, Picker};

fn details(kind: Kind, active: bool) -> (&'static str, &'static Icon, &'static str) {
    match kind {
        Kind::Camera => (
            "camera",
            &icons::CAMERA,
            if active { "Stop camera" } else { "Camera" },
        ),
        Kind::Screen => (
            "screen",
            &icons::PRESENT,
            if active {
                "Stop sharing"
            } else {
                "Share screen"
            },
        ),
    }
}

fn can_share(s: &State) -> bool {
    s.call().is_some_and(|(client, call)| {
        client.session.capabilities().video
            && call.status == discidium_core::voice::Status::Connected
    })
}

fn toggle(s: &State, kind: Kind, prefix: &str, size: f32, p: &Palette) -> El {
    let active = s.broadcast.active(kind);
    let (name, glyph, title) = details(kind, active);
    bare_button(format!("{prefix}-{name}"), title, size, p)
        .help_above()
        .child(
            icon(glyph, (size * 0.6).round())
                .color(if active { p.online_text } else { p.muted })
                .group_color(if active { p.online_text } else { p.heading }),
        )
        .on_press(move |s: &mut State| s.toggle_capture(kind))
}

fn settings(prefix: &str, size: f32, p: &Palette) -> El {
    bare_button(format!("{prefix}-settings"), "Stream settings", size, p)
        .help_above()
        .on_press(State::edit_share)
        .child(
            icon(&icons::CHEVRON_DOWN, 14.0)
                .color(p.muted)
                .group_color(p.heading),
        )
}

pub(super) fn stage_buttons(s: &State, p: &Palette) -> Option<El> {
    let size = 36.0;
    can_share(s).then(|| {
        row()
            .center_y()
            .gap(4.0)
            .children([Kind::Camera, Kind::Screen].map(|kind| toggle(s, kind, "stage", size, p)))
            .children(
                s.broadcast
                    .active(Kind::Screen)
                    .then(|| settings("stage", size, p).w(18.0)),
            )
    })
}

pub(super) fn live_buttons(s: &State, p: &Palette) -> Vec<El> {
    if !can_share(s) {
        return Vec::new();
    }
    [Kind::Camera, Kind::Screen]
        .into_iter()
        .filter(|kind| s.broadcast.active(*kind))
        .map(|kind| {
            toggle(s, kind, "live", 32.0, p)
                .fill(p.online.alpha(0.2))
                .hover(p.online.alpha(0.34))
        })
        .collect()
}

pub(super) fn panel_buttons(s: &State, pinned: bool, p: &Palette) -> Vec<El> {
    if !can_share(s) {
        return Vec::new();
    }
    [Kind::Camera, Kind::Screen]
        .into_iter()
        .map(|kind| {
            let active = s.broadcast.active(kind);
            let (rest, lit) = if active {
                (p.online.alpha(0.2), p.online.alpha(0.34))
            } else {
                (p.chip, p.chip_hover)
            };
            let button = toggle(s, kind, "share", 32.0, p)
                .w_full()
                .fill(rest)
                .hover(lit)
                .modal_exempt(pinned);
            let arrow = (active && kind == Kind::Screen).then(|| {
                settings("share", 32.0, p).w(22.0).modal_exempt(pinned).pin(
                    None,
                    Some(0.0),
                    Some(0.0),
                    None,
                )
            });
            el().w(0.0).grow(1.0).child(button).children(arrow)
        })
        .collect()
}

pub(super) fn view(s: &State, p: &Palette, height: f32) -> Option<El> {
    let chooser = s.broadcast.chooser.as_ref()?;
    let short = height < 600.0;
    let screen = chooser.kind == Kind::Screen;
    let visible_to_stream = !screen && s.broadcast.active(Kind::Screen);
    let title = if chooser.editing {
        "Stream settings"
    } else if screen {
        "Share your screen"
    } else {
        "Turn on your camera"
    };
    let mut card = col()
        .w(match (&chooser.picker, screen) {
            (Picker::Preview(_), true) => 652.0,
            (_, true) => 612.0,
            _ => 496.0,
        })
        .shrink()
        .min_h(0.0)
        .child(panel_header(
            title,
            "capture-close",
            "Cancel",
            p,
            State::cancel_capture_preview,
        ));
    let mut body = col()
        .key("capture-content")
        .w_full()
        .min_h(0.0)
        .shrink()
        .px(16.0)
        .py(if screen && short { 10.0 } else { 16.0 })
        .gap(10.0)
        .max_h(if !screen {
            300.0
        } else if matches!(chooser.picker, Picker::List(_)) {
            568.0
        } else {
            (height - 162.0).max(318.0)
        })
        .scroll(ScrollSpec::default());
    let again = || {
        text_button(
            "capture-back",
            if chooser.editing {
                "Change source"
            } else {
                "Choose again"
            },
            p,
        )
        .on_press(State::choose_again)
    };
    let mut footer = row()
        .w_full()
        .padding(14.0)
        .center_y()
        .justify_between()
        .gap(10.0);
    match &chooser.picker {
        Picker::Warning => {
            body = body.child(text("Your screen share may show the camera preview to viewers.").role("alert").font(SMALL_STRONG).color(p.heading).wrap())
                .child(note("If you're sharing this window or display, stop sharing first to keep the preview private.", p));
            footer = footer
                .child(
                    text_button("capture-cancel", "Cancel", p)
                        .on_press(State::cancel_capture_preview),
                )
                .child(
                    button("capture-confirm", "Choose camera", Tone::Primary, p)
                        .on_press(State::confirm_camera_preview),
                );
        }
        Picker::Loading(_) => {
            body = body
                .child(spinner(20.0, p))
                .child(note("Looking for available sources…", p));
        }
        Picker::Problem(problem) => {
            body = body.child(
                text(problem.as_str())
                    .color(p.danger_text)
                    .wrap()
                    .role("alert"),
            );
            footer = footer.child(again());
        }
        Picker::List(list) if screen => {
            body = body.child(screen::sources(list, p));
        }
        Picker::List(list) => {
            body = body.child(note(
                if visible_to_stream {
                    "Choose a camera. Your screen share may show its preview."
                } else {
                    "Choose a source to preview before sharing."
                },
                p,
            ));
            for (index, choice) in list.iter().enumerate() {
                let title = choice.name.as_str();
                body = body.child(
                    row()
                        .key(format!("capture-source-{index}"))
                        .w_full()
                        .h(42.0)
                        .center_y()
                        .gap(10.0)
                        .px(12.0)
                        .radius(7.0)
                        .fill(p.chat)
                        .hover(p.selected)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .role("button")
                        .label(title.to_owned())
                        .child(icon(&icons::CAMERA, 18.0).color(p.muted))
                        .child(
                            text(title)
                                .font(SMALL_STRONG)
                                .color(p.text)
                                .truncate()
                                .grow(1.0)
                                .min_w(0.0)
                                .shrink()
                                .help_when_truncated(title.to_owned()),
                        )
                        .on_press(move |s: &mut State| s.select_source(index)),
                );
            }
        }
        Picker::Preview(selected) => {
            let size = selected.size;
            let ready = size.is_some();
            let preview = el()
                .key("capture-preview")
                .center()
                .clip_rounded(8.0)
                .native_surface(selected.capture.surface(), SurfaceFit::Fit)
                .children((!ready).then(|| spinner(22.0, p)));
            let preview = if screen {
                let height = if short { 134.0 } else { 169.0 };
                let [w, h] = size.unwrap_or([16, 9]).map(|d| d as f32);
                let scale = (300.0 / w).min(height / h);
                el().w_full()
                    .h(height)
                    .center()
                    .child(preview.size(w * scale, h * scale))
            } else {
                preview.w_full().h(164.0).fill(Color::BLACK)
            };
            let label = text(selected.label.as_str())
                .key("capture-label")
                .font(SMALL_STRONG)
                .color(p.heading)
                .truncate_middle()
                .help_when_truncated(selected.label.clone());
            if screen {
                let badge = match selected.source {
                    Some(rune::ScreenSourceKind::Display) => icon(&icons::DESKTOP, 20.0)
                        .key("capture-display-icon")
                        .color(p.muted),
                    Some(rune::ScreenSourceKind::Window) => match &chooser.app_icon {
                        Some(pixels) => el()
                            .key("capture-app-icon")
                            .size(20.0, 20.0)
                            .pixels_fit(pixels, SurfaceFit::Fit),
                        None => icon(&icons::APP_WINDOW, 20.0)
                            .key("capture-window-icon")
                            .color(p.muted),
                    },
                    _ => icon(&icons::PRESENT, 20.0).color(p.muted),
                };
                let label = row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(badge)
                    .child(
                        label
                            .font(crate::palette::ENTRY)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    )
                    .child(screen::cursor(
                        chooser.show_cursor,
                        selected.source.is_none(),
                        p,
                    ));
                let audio = if s.voice.testing {
                    note("Stop the microphone test to include system audio.", p)
                } else {
                    audio::controls(chooser, p, short)
                };
                body = body.child(
                    row()
                        .w_full()
                        .gap(16.0)
                        .child(
                            col()
                                .w(300.0)
                                .gap(8.0)
                                .child(preview)
                                .child(label)
                                .child(screen::quality(chooser, p)),
                        )
                        .child(el().w(1.0).fill(p.separator))
                        .child(col().grow(1.0).min_w(0.0).child(audio)),
                );
            } else {
                body = body.child(label).child(preview).child(note(
                    if visible_to_stream {
                        "Your screen share may show this preview."
                    } else {
                        "Your camera is not being sent to the call yet."
                    },
                    p,
                ));
            }
            let can_start = ready && chooser.audio_ready();
            let action = if chooser.editing {
                "Save changes"
            } else if screen {
                "Go live"
            } else {
                "Turn on camera"
            };
            footer = footer.child(again());
            footer = footer.child(
                button("capture-start", action, Tone::Primary, p)
                    .on_press(State::start_sharing)
                    .disabled(!can_start)
                    .opacity(if can_start { 1.0 } else { 0.5 }),
            );
        }
    }
    card = card.child(with_scroll_bar(body, p));
    if !matches!(&chooser.picker, Picker::List(_) | Picker::Loading(_)) {
        card = card.child(footer);
    }
    let key = match chooser.picker {
        Picker::List(_) => "capture-picker",
        Picker::Preview(_) => "capture-setup",
        Picker::Loading(_) | Picker::Warning | Picker::Problem(_) => "capture-dialog",
    };
    Some(dialog(key, title, p, State::cancel_capture_preview, card))
}
