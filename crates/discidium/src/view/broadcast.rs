use rune::{Color, Cursor, El, Icon, ScrollSpec, SurfaceFit, col, el, icon, row, text};

use super::controls::{
    Tone, button, dialog, icon_button, note, panel_header, spinner, switch, text_button,
    with_scroll_bar,
};
use crate::icons;
use crate::palette::{Palette, SMALL_STRONG};
use crate::state::State;
use crate::state::broadcast::{Chooser, Kind, Picker};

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

pub(super) fn buttons(s: &State, stage: bool, pinned: bool, p: &Palette) -> Option<El> {
    let (client, call) = s.call()?;
    if !client.session.capabilities().video
        || call.status != discidium_core::voice::Status::Connected
    {
        return None;
    }
    let mut buttons = row().gap(4.0);
    if !stage {
        buttons = buttons.w_full().mt(6.0);
    }
    for kind in [Kind::Camera, Kind::Screen] {
        let active = s.broadcast.active(kind);
        let (name, glyph, title) = details(kind, active);
        let key = format!("{}-{name}", if stage { "stage" } else { "share" });
        let ink = if active { p.danger_text } else { p.text };
        let button = if stage {
            icon_button(key, title, glyph, 36.0, p).help_above()
        } else {
            row()
                .key(key)
                .h(30.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .center()
                .gap(5.0)
                .cursor(Cursor::Pointer)
                .role("button")
                .label(title)
                .focusable(true)
                .child(icon(glyph, 15.0).color(ink))
                .child(
                    text(title)
                        .font(SMALL_STRONG)
                        .color(ink)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                )
        };
        buttons = buttons.child(
            button
                .radius(7.0)
                .fill(if active { p.danger.alpha(0.2) } else { p.hover })
                .hover(p.selected)
                .modal_exempt(pinned)
                .on_press(move |s: &mut State| s.toggle_capture(kind)),
        );
    }
    Some(buttons)
}

fn audio(chooser: &Chooser, p: &Palette) -> El {
    if !cfg!(any(target_os = "linux", windows)) {
        return note("System audio sharing isn't available on this platform.", p);
    }
    row().w_full().center_y().gap(14.0)
        .child(col().grow(1.0).shrink().min_w(0.0).gap(3.0)
            .child(text("Include system audio").font(SMALL_STRONG).color(p.heading))
            .child(note("Shares all sounds on the default output, even for one window. Use another output for the call to avoid echo.", p)))
        .child(switch("include-audio", "Include system audio", chooser.audio, p, |s: &mut State| {
            if let Some(chooser) = &mut s.broadcast.chooser {
                chooser.audio = !chooser.audio;
            }
        }))
}

pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    let chooser = s.broadcast.chooser.as_ref()?;
    let screen = chooser.kind == Kind::Screen;
    let visible_to_stream = !screen && s.broadcast.active(Kind::Screen);
    let kind = chooser.kind;
    let title = if screen {
        "Share your screen"
    } else {
        "Turn on your camera"
    };
    let mut card = col().w(496.0).shrink().min_h(0.0).child(panel_header(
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
        .padding(16.0)
        .gap(10.0)
        .max_h(300.0)
        .scroll(ScrollSpec::default());
    let again = || {
        text_button("capture-back", "Choose again", p)
            .on_press(move |s: &mut State| s.toggle_capture(kind))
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
                let glyph = if !screen {
                    &icons::CAMERA
                } else if choice.screen {
                    &icons::DESKTOP
                } else {
                    &icons::PRESENT
                };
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
                        .child(icon(glyph, 18.0).color(p.muted))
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
        Picker::Preview {
            capture,
            ready,
            label,
        } => {
            let preview = el()
                .key("capture-preview")
                .w_full()
                .h(if screen { 140.0 } else { 164.0 })
                .center()
                .clip_rounded(8.0)
                .fill(Color::BLACK)
                .native_surface(capture.surface(), SurfaceFit::Fit);
            body = body
                .child(
                    text(label.as_str())
                        .key("capture-label")
                        .font(SMALL_STRONG)
                        .color(p.heading)
                        .truncate_middle()
                        .help_when_truncated(label.clone()),
                )
                .child(preview.children((!*ready).then(|| spinner(22.0, p))));
            if screen {
                body = body.child(if s.voice.testing {
                    note("Stop the microphone test to include system audio.", p)
                } else {
                    audio(chooser, p)
                });
            } else {
                body = body.child(note(
                    if visible_to_stream {
                        "Your screen share may show this preview."
                    } else {
                        "Your camera is not being sent to the call yet."
                    },
                    p,
                ));
            }
            footer = footer.child(again()).child(
                button(
                    "capture-start",
                    if screen { "Go live" } else { "Turn on camera" },
                    Tone::Primary,
                    p,
                )
                .on_press(State::start_sharing)
                .disabled(!ready)
                .opacity(if *ready { 1.0 } else { 0.5 }),
            );
        }
    }
    card = card.child(with_scroll_bar(body, p)).child(footer);
    Some(dialog(
        "capture-dialog",
        title,
        p,
        State::cancel_capture_preview,
        card,
    ))
}
