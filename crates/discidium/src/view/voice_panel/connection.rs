use discidium_core::CallState;
use rune::{Align, El, ScrollSpec, Side, Tx, col, el, icon, row, text};

use super::super::controls::{Tone, divider, marked_button, popover, with_scroll_bar};
use super::{described, notice, status_ink};
use crate::clock::Today;
use crate::format::file_size;
use crate::icons;
use crate::palette::{DETAIL, DETAIL_STRONG, Palette, SMALL, SMALL_STRONG, TITLE};
use crate::state::{Popover, State};

mod graph;
#[cfg(test)]
mod tests;

const PROBLEM_LINES: usize = 3;

struct Shown<'a> {
    call: &'a CallState,
    problem: Option<&'a str>,
    today: Today,
    debug: bool,
    compact: bool,
}

fn line(name: &str, value: String, p: &Palette) -> El {
    row()
        .w_full()
        .center_y()
        .gap(5.0)
        .child(text(name.to_owned()).font(DETAIL).color(p.text))
        .child(text(value).font(DETAIL_STRONG).color(p.heading))
}

fn loss(call: &CallState) -> String {
    call.stats
        .and_then(|stats| stats.outbound_loss)
        .map_or_else(
            || "No data".to_owned(),
            |loss| format!("{:.1}%", loss * 100.0),
        )
}

fn details(call: &CallState, p: &Palette) -> El {
    let rows = col().key("connection-details").w_full().gap(2.0);
    let Some(stats) = call.stats else {
        return rows.child(
            text("Waiting for the voice server")
                .font(SMALL)
                .color(p.muted),
        );
    };
    rows.child(line("Transport:", "WebRTC / UDP".to_owned(), p))
        .child(line("Ping responses:", stats.responses.to_string(), p))
        .child(line("Sent:", file_size(stats.sent), p))
        .child(line("Received:", file_size(stats.received), p))
}

fn report(call: &CallState) -> String {
    let mut report = format!("Voice: {}", described(call.status));
    if let Some(region) = &call.region {
        report.push_str(&format!("\nRegion: {region}"));
    }
    if let Some(stats) = call.stats {
        report.push_str(&format!(
            "\nAverage ping: {} ms\nLast ping: {} ms\nOutbound packet loss: {}\nPing responses: {}\nSent: {}\nReceived: {}",
            stats.average_ms, stats.ping_ms, loss(call), stats.responses, file_size(stats.sent), file_size(stats.received),
        ));
    }
    report
}

fn heading(call: &CallState, p: &Palette) -> El {
    row()
        .w_full()
        .border_sides([0.0, 0.0, 2.0, 0.0], p.separator)
        .justify_between()
        .child(
            el().pb(10.0)
                .border_sides([0.0, 0.0, 2.0, 0.0], p.mention)
                .child(text("Connection").font(TITLE).color(p.mention)),
        )
        .child(
            text(described(call.status))
                .key("connection-status")
                .role("status")
                .font(SMALL_STRONG)
                .color(status_ink(call.status, p))
                .pt(2.0),
        )
}

pub(super) fn panel(s: &State, compact: bool, p: &Palette) -> Option<El> {
    let (client, call) = s.call()?;
    let shown = Shown {
        call: &call,
        problem: s.voice.problem.as_deref(),
        today: client.today(),
        debug: s.call_screen.debug_connection,
        compact,
    };
    Some(card(&shown, p))
}

fn card(shown: &Shown<'_>, p: &Palette) -> El {
    let &Shown {
        call,
        problem,
        ref today,
        debug,
        compact,
    } = shown;
    let gap = if compact { 8.0 } else { 12.0 };
    let top = col()
        .w_full()
        .px(16.0)
        .pt(16.0)
        .pb(gap)
        .gap(gap)
        .child(heading(call, p))
        .children(problem.map(|words| notice(words, p.danger_text, PROBLEM_LINES).pb(0.0)));
    let mut body = col()
        .key("connection-body")
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .px(16.0)
        .pb(12.0)
        .gap(gap)
        .children((!compact || !debug).then(|| graph::view(call, today, compact, p)));
    if let Some(region) = &call.region {
        body = body.child(line("Region:", region.to_string(), p));
    }
    if let Some(stats) = call.stats {
        let readings = col()
            .w_full()
            .gap(2.0)
            .child(line("Average ping:", format!("{} ms", stats.average_ms), p))
            .child(line("Last ping:", format!("{} ms", stats.ping_ms), p))
            .child(line("Outbound packet loss rate:", loss(call), p));
        body = body.child(readings);
    }
    if debug {
        body = body.child(details(call, p));
    } else if !compact {
        body = body.child(
            text("Above 250 ms, audio may lag. If packet loss exceeds 10%, your voice may sound robotic. Try disconnecting and rejoining the call.")
                .font(SMALL).color(p.muted).wrap(),
        );
    }
    let actions = row()
        .w_full()
        .gap(8.0)
        .child(
            marked_button(
                "debug-connection",
                if debug { "Back" } else { "Debug" },
                Some(if debug {
                    &icons::ARROW_LEFT
                } else {
                    &icons::NOISE
                }),
                Tone::Secondary,
                p,
            )
            .grow(1.0)
            .on_press(|s: &mut State| {
                s.call_screen.debug_connection = !s.call_screen.debug_connection
            }),
        )
        .child(
            marked_button(
                "copy-connection",
                "Copy stats",
                Some(&icons::COPY),
                Tone::Secondary,
                p,
            )
            .grow(1.0)
            .on_press(|s: &mut State, tx: &mut Tx| {
                if let Some((_, call)) = s.call() {
                    tx.copy(report(&call));
                }
            }),
        );
    let mut footer = col()
        .w_full()
        .px(16.0)
        .pb(16.0)
        .gap(10.0)
        .child(divider(p))
        .child(actions);
    if call.privacy_code.is_some() {
        footer = footer.child(
            row()
                .w_full()
                .h(32.0)
                .px(10.0)
                .gap(6.0)
                .center_y()
                .radius(8.0)
                .fill(p.online.alpha(0.12))
                .child(icon(&icons::LOCK, 14.0).color(p.online_text))
                .child(
                    text("End-to-end encrypted")
                        .font(SMALL_STRONG)
                        .color(p.online_text),
                ),
        );
    }
    popover("connection-panel", p)
        .w(336.0)
        .role("dialog")
        .label("Voice connection")
        .modal(true, |s: &mut State| s.call_screen.ping = Popover::Closed)
        .anchored_fit("call-signal", Side::Top, Align::Start, 10.0)
        .child(top)
        .child(with_scroll_bar(body, p))
        .child(footer)
}
