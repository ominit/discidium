use discidium_core::CallState;
use discidium_core::voice::Status;
use rune::{Color, Cursor, El, col, el, icon, memo, row, text};

use super::call::hung_up;
use super::controls::icon_button;
use crate::icons;
use crate::palette::{NAME, Palette, SMALL, SMALL_STRONG, TIME};
use crate::state::State;

const TOOL: f32 = 32.0;

const fn described(status: Status) -> &'static str {
    match status {
        Status::Connecting => "Connecting",
        Status::Authenticating => "Checking in",
        Status::OpeningMedia => "Opening the line",
        Status::Connected => "Voice connected",
        Status::Reconnecting => "Reconnecting",
    }
}

fn signal(call: &CallState, p: &Palette) -> El {
    let ink = if call.status == Status::Connected {
        p.online
    } else {
        p.idle
    };
    let quality = call.ping_ms.map_or_else(
        || described(call.status).to_owned(),
        |ping| format!("{ping} ms"),
    );
    let square = el()
        .key("call-signal")
        .size(36.0, 36.0)
        .radius(8.0)
        .center()
        .fill(ink.alpha(0.12))
        .role("img")
        .label(format!("Ping: {quality}"))
        .help(quality)
        .help_above()
        .child(icon(&icons::SIGNAL, 18.0).color(ink));
    if call.privacy_code.is_some() {
        square.help_row("End-to-end encrypted")
    } else {
        square
    }
}

pub(super) fn clock(s: &State, ink: Color) -> El {
    let clock = s.call_screen.clock();
    text(clock.get().to_string())
        .key("call-time")
        .font(TIME)
        .font_features([(*b"tnum", 1)])
        .color(ink)
        .live_text_reflow(clock)
}

fn words(s: &State, call: &CallState, place: &str, p: &Palette) -> El {
    let channel = call.channel;
    let mut name = row()
        .key("call-place")
        .max_w_full()
        .min_w(0.0)
        .radius(4.0)
        .child(
            text(place.to_owned())
                .font(NAME)
                .color(if call.status == Status::Connected {
                    p.online_text
                } else {
                    p.text
                })
                .group_color(p.heading)
                .truncate()
                .help_when_truncated(place.to_owned())
                .shrink()
                .min_w(0.0),
        );
    if s.call_here().is_some() {
        name = name
            .hover_group()
            .cursor(Cursor::Pointer)
            .role("button")
            .label(format!("Open {place}"))
            .focusable(true)
            .on_press(move |s: &mut State| s.reveal_channel(channel));
    }
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .items_start()
        .child(name)
        .child(clock(s, p.muted).font(SMALL).min_h(18.0))
}

fn noise(on: bool, p: &Palette) -> El {
    let label = if on {
        "Turn off noise suppression"
    } else {
        "Turn on noise suppression"
    };
    let ink = if on { p.online_text } else { p.muted };
    el().key("toggle-noise-suppression")
        .size(TOOL, TOOL)
        .radius(8.0)
        .center()
        .hover(p.hover)
        .press(p.selected)
        .cursor(Cursor::Pointer)
        .role("switch")
        .label("Noise suppression")
        .checked(on)
        .help(label)
        .help_above()
        .focusable(true)
        .on_press(|s: &mut State| {
            s.change_settings(|settings| {
                settings.voice.noise_suppression = !settings.voice.noise_suppression;
            });
        })
        .child(icon(&icons::NOISE, 20.0).color(ink))
}

fn notice(words: &str, ink: Color) -> El {
    row()
        .key(format!("call-notice-{words}"))
        .w_full()
        .pb(6.0)
        .gap(6.0)
        .role("alert")
        .child(icon(&icons::ALERT, 14.0).color(ink))
        .child(
            text(words.to_owned())
                .font(TIME)
                .color(ink)
                .wrap_anywhere()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
}

fn watching(name: &str, p: &Palette) -> El {
    row()
        .key("watching-strip")
        .w_full()
        .h(32.0)
        .pt(4.0)
        .gap(6.0)
        .center_y()
        .child(icon(&icons::DESKTOP, 14.0).color(p.muted))
        .child(
            text(format!("Watching {name}"))
                .font(SMALL_STRONG)
                .color(p.text)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            icon_button(
                "strip-stop-watching",
                "Stop watching",
                &icons::CLOSE,
                28.0,
                p,
            )
            .on_press(|s: &mut State| s.stop_watching()),
        )
}

pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    let (client, call) = s.call()?;
    let place = client.session.cache().voice_place(call.channel);
    let stream = s.watched().filter(|stream| !stream.stage.is_over());
    let stream = stream.map(|stream| {
        client.session.cache().user(stream.owner).map_or_else(
            || "a stream".to_owned(),
            |user| user.display_name().to_owned(),
        )
    });
    let suppressing = s.settings.voice.noise_suppression;
    let version = (
        (call.channel, described(call.status), call.ping_ms),
        call.privacy_code.is_some(),
        s.call_here().is_some(),
        &place,
        &stream,
        &s.voice.problem,
        suppressing,
    );
    let unsettled = (call.status != Status::Connected).then(|| described(call.status));
    let build = || {
        col()
            .key("call-strip")
            .w_full()
            .padding(8.0)
            .fill(p.dock_lit)
            .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
            .children(unsettled.map(|words| notice(words, p.idle)))
            .children(
                s.voice
                    .problem
                    .as_deref()
                    .map(|words| notice(words, p.danger_text)),
            )
            .child(
                row()
                    .key("call-line")
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(signal(&call, p))
                    .child(words(s, &call, &place, p))
                    .child(noise(suppressing, p))
                    .child(
                        super::controls::bare_button("leave-call", "Leave the call", TOOL, p)
                            .help_above()
                            .child(hung_up(20.0, p.muted).group_color(p.heading))
                            .on_press(|s: &mut State| s.leave_voice()),
                    ),
            )
            .children(stream.as_deref().map(|name| watching(name, p)))
    };
    Some(memo("call-strip", version, build))
}
