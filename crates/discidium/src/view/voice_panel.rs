use std::time::Duration;

use discidium_core::CallState;
use discidium_core::voice::Status;
use rune::{Align, Color, Cursor, Curve, El, Side, Tx, col, el, icon, memo, row, text};

use super::call::hung_up;
use super::controls::icon_button;
use crate::icons;
use crate::palette::{NAME, Palette, SMALL, SMALL_STRONG, TIME};
use crate::state::{Popover, State};

mod connection;

const TOOL: f32 = 32.0;
const TOOL_GAP: f32 = 2.0;
const STRIP: &str = "call-strip";
const SLIDE: Curve = Curve::ease_in_out(0.16);

const fn described(status: Status) -> &'static str {
    match status {
        Status::Connecting => "Connecting",
        Status::Authenticating => "Checking in",
        Status::OpeningMedia => "Opening the line",
        Status::Connected => "Voice connected",
        Status::Reconnecting => "Reconnecting",
    }
}

fn status_ink(status: Status, p: &Palette) -> Color {
    if status == Status::Connected {
        p.online_text
    } else {
        p.idle
    }
}

fn quality(call: &CallState) -> String {
    call.ping_ms().map_or_else(
        || described(call.status).to_owned(),
        |ping| format!("{ping} ms"),
    )
}

fn signal(call: &CallState, pinned: bool, p: &Palette) -> El {
    let ink = if call.status == Status::Connected {
        p.online
    } else {
        p.idle
    };
    el().key("call-signal")
        .size(36.0, 36.0)
        .radius(8.0)
        .center()
        .fill(ink.alpha(if pinned { 0.24 } else { 0.12 }))
        .hover(ink.alpha(0.2))
        .role("button")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .label(format!("Ping: {}", quality(call)))
        .hover_delays(Duration::from_millis(350), Duration::ZERO)
        .on_hover_change(|s: &mut State, inside, _tx: &mut Tx| s.call_screen.ping.hover(inside))
        .on_press(|s: &mut State| {
            s.call_screen.debug_connection = false;
            s.call_screen.ping.toggle();
        })
        .modal_exempt(pinned)
        .child(icon(&icons::SIGNAL, 18.0).color(ink))
}

pub(super) fn ping(s: &State, cx: &rune::Cx<State>, p: &Palette) -> Option<El> {
    match s.call_screen.ping {
        Popover::Closed => return None,
        Popover::Open => {
            let compact = cx
                .layout("call-signal")
                .is_some_and(|[_, top, ..]| top < 490.0);
            return connection::panel(s, compact, p);
        }
        Popover::Peeking => {}
    }
    let (_, call) = s.call()?;
    let bubble = col()
        .key("call-ping")
        .items_center()
        .anchored_fit("call-signal", Side::Top, Align::Center, 5.0)
        .child(
            row()
                .px(10.0)
                .py(7.0)
                .radius(8.0)
                .fill(p.popover)
                .border(1.0, p.outline)
                .child(text(quality(&call)).font(SMALL_STRONG).color(p.heading)),
        )
        .child(
            el().size(8.0, 8.0)
                .mt(-5.0)
                .rotate(std::f32::consts::FRAC_PI_4)
                .fill(p.popover)
                .border_sides([0.0, 1.0, 1.0, 0.0], p.outline),
        );
    Some(bubble)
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
                .truncate_fade()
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
        .w(0.0)
        .grow(1.0)
        .h(TOOL)
        .radius(8.0)
        .center()
        .fill(p.chip)
        .hover(p.chip_hover)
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

fn live(s: &State, open: bool, p: &Palette) -> Option<El> {
    let buttons = super::broadcast::live_buttons(s, p);
    if buttons.is_empty() || open {
        return None;
    }
    Some(row().key("call-live").gap(TOOL_GAP).children(buttons))
}

fn notice(words: &str, ink: Color, most_lines: usize) -> El {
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
                .max_lines(most_lines)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
}

fn watching(name: &str, pinned: bool, p: &Palette) -> El {
    let label = format!("Watching {name}");
    row()
        .key("watching-strip")
        .w_full()
        .h(32.0)
        .pt(4.0)
        .gap(6.0)
        .center_y()
        .child(icon(&icons::DESKTOP, 14.0).color(p.muted))
        .child(
            text(label.as_str())
                .font(SMALL_STRONG)
                .color(p.text)
                .truncate()
                .help_when_truncated(label)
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
            .modal_exempt(pinned)
            .on_press(|s: &mut State| s.stop_watching()),
        )
}

pub(super) fn talk_label(s: &State) -> Option<String> {
    let (_, call) = s.call()?;
    let voice = &s.settings.voice;
    (voice.push_to_talk
        && !voice.muted
        && !voice.deafened
        && !s.voice.testing
        && call.status == Status::Connected)
        .then(|| {
            if s.talk.held() {
                "Release to stop talking".to_owned()
            } else if s.talk.problem.is_some() || s.talk.pending || s.talk.recording {
                "Hold here to talk".to_owned()
            } else {
                format!("Hold {} to talk", s.talk_key_label())
            }
        })
}

pub(super) fn talk_button(s: &State, label: &str, pinned: bool, p: &Palette) -> El {
    let held = s.talk.held();
    let ink = if held { p.online_text } else { p.text };
    row()
        .key("talk-hold")
        .h(30.0)
        .radius(6.0)
        .center()
        .gap(6.0)
        .fill(if held { p.online.alpha(0.18) } else { p.hover })
        .role("button")
        .label(label.to_owned())
        .cursor(Cursor::Pointer)
        .modal_exempt(pinned)
        .child(icon(&icons::MICROPHONE, 15.0).color(ink))
        .child(
            text(label.to_owned())
                .font(SMALL_STRONG)
                .color(ink)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .on_drag(
            |s: &mut State, drag: &mut rune::Drag, _tx: &mut Tx| match drag.phase {
                rune::Phase::Down => s.push_to_talk(true),
                rune::Phase::Up => s.push_to_talk(false),
                rune::Phase::Move => {}
            },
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
    let pinned = s.call_screen.ping == Popover::Open;
    let open = s.call_screen.controls || pinned;
    let talk = talk_label(s);
    let version = (
        &talk,
        s.broadcast.active(crate::state::broadcast::Kind::Camera),
        s.broadcast.active(crate::state::broadcast::Kind::Screen),
        (call.channel, described(call.status), call.ping_ms()),
        (pinned, open),
        s.call_here().is_some(),
        &place,
        &stream,
        &s.voice.problem,
        suppressing,
    );
    let unsettled = (!pinned && call.status != Status::Connected).then(|| described(call.status));
    let problem = s.voice.problem.as_deref().filter(|_| !pinned);
    let build = || {
        col()
            .key(STRIP)
            .w_full()
            .padding(8.0)
            .fill(p.dock_lit)
            .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
            .hover_delays(Duration::from_millis(120), Duration::from_millis(220))
            .on_hover_change(|s: &mut State, inside, tx: &mut Tx| {
                s.call_screen.controls = inside || (tx.focus_visible() && tx.focus_within(STRIP));
            })
            .on_focus_within_change(|s: &mut State, focused, tx: &mut Tx| {
                s.call_screen.controls = (focused && tx.focus_visible()) || tx.is_hovered(STRIP);
            })
            .children(unsettled.map(|words| notice(words, p.idle, 0)))
            .children(problem.map(|words| notice(words, p.danger_text, 0)))
            .child(
                row()
                    .key("call-line")
                    .w_full()
                    .gap(6.0)
                    .center_y()
                    .child(signal(&call, pinned, p))
                    .child(words(s, &call, &place, p))
                    .children(live(s, open, p))
                    .child(
                        super::controls::bare_button("leave-call", "Leave the call", TOOL, p)
                            .help_above()
                            .modal_exempt(pinned)
                            .child(hung_up(20.0, p.muted).group_color(p.heading))
                            .on_press(|s: &mut State| s.leave_voice()),
                    ),
            )
            .child(
                el().key("call-controls")
                    .w_full()
                    .animated_height_auto(open, SLIDE)
                    .child(
                        row()
                            .w_full()
                            .pt(6.0)
                            .gap(6.0)
                            .children(super::broadcast::panel_buttons(s, pinned, p))
                            .child(noise(suppressing, p).modal_exempt(pinned)),
                    ),
            )
            .children(
                talk.as_deref()
                    .map(|label| talk_button(s, label, pinned, p).w_full().mt(6.0)),
            )
            .children(stream.as_deref().map(|name| watching(name, pinned, p)))
    };
    Some(memo(STRIP, version, build))
}
