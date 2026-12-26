use rune::{Cursor, El, col, el, icon, row, text};

use super::controls::{icon_button, spinner};
use super::sound::bar;
use crate::format::length;
use crate::icons;
use crate::palette::{NAME, Palette, SMALL};
use crate::state::State;
use crate::state::recording::VoiceNote;

pub(super) fn start_button(p: &Palette) -> El {
    icon_button(
        "record-voice",
        "Record a voice message",
        &icons::MICROPHONE,
        36.0,
        p,
    )
    .on_press(|s: &mut State| s.start_recording())
}

pub(super) fn view(note: &VoiceNote, p: &Palette) -> El {
    let running = note.is_running();
    let state = if note.is_sending() {
        "Sending"
    } else if running {
        "Recording"
    } else {
        "Not sent yet"
    };
    row()
        .key("voice-note")
        .w_full()
        .h(super::sidebar::PANEL)
        .px(8.0)
        .gap(10.0)
        .center_y()
        .child(
            icon_button("discard-recording", "Discard", &icons::TRASH, 36.0, p)
                .on_press(|s: &mut State| s.discard_recording()),
        )
        .child(
            el().size(10.0, 10.0)
                .radius(5.0)
                .fill(if running { p.danger } else { p.faint }),
        )
        .child(
            text(length(note.seconds))
                .key("recording-length")
                .font(NAME)
                .color(p.heading)
                .min_w(40.0),
        )
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h(28.0)
                .gap(2.0)
                .center_y()
                .justify_end()
                .clip_rounded(4.0)
                .children(note.levels.iter().map(|level| bar(*level, 26.0, p.link))),
        )
        .child(col().child(text(state).font(SMALL).color(p.muted)))
        .child(if note.is_sending() {
            el().size(36.0, 36.0).center().child(spinner(18.0, p))
        } else {
            el().key("send-recording")
                .size(36.0, 36.0)
                .radius(8.0)
                .center()
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("button")
                .label("Send voice message")
                .help("Send voice message")
                .focusable(true)
                .on_press(|s: &mut State| s.send_recording())
                .child(icon(&icons::SEND, 20.0).color(p.link))
        })
}
