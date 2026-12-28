use std::time::Duration;

use discidium_core::CallState;
use rune::{El, LineCap, Shape, canvas, col, el, row, text};

use crate::clock::Today;
use crate::palette::{Palette, SMALL, TICKING};

const W: f32 = 250.0;
const H: f32 = 76.0;

pub(super) fn view(call: &CallState, today: &Today, compact: bool, p: &Palette) -> El {
    let height_pt = if compact { 76.0 } else { 114.0 };
    let base = col()
        .key("ping-graph")
        .w_full()
        .h(height_pt)
        .radius(6.0)
        .fill(p.sidebar)
        .padding(9.0);
    let Some(stats) = call.stats else {
        return base
            .center()
            .child(text("Measuring ping…").font(SMALL).color(p.muted));
    };
    let peak = call.pings.iter().map(|(_, ms)| *ms).max().unwrap_or(0);
    let top = u64::from(peak.max(10)).div_ceil(10) * 10;
    let span = call
        .pings
        .front()
        .map(|(at, _)| stats.at.saturating_duration_since(*at))
        .unwrap_or_default()
        .clamp(Duration::from_secs(30), CallState::HISTORY);
    let mut shape = Shape::new();
    for y in [0.0, H / 2.0, H] {
        shape = shape.line([0.0, y], [W, y], 1.0, LineCap::Butt, p.separator);
    }
    for x in [0.0, W / 4.0, W / 2.0, W * 0.75, W] {
        shape = shape.line([x, 0.0], [x, H], 1.0, LineCap::Butt, p.separator);
    }
    let height = |ms: u32| H - (H - 2.0) * (ms as f32 / top as f32) - 1.0;
    let mut points = Vec::with_capacity(call.pings.len() * 2);
    let mut previous = None;
    for &(at, value) in call.pings.iter() {
        let age = stats.at.saturating_duration_since(at);
        let x = W * (1.0 - age.as_secs_f32() / span.as_secs_f32());
        let y = height(value);
        if let Some(last) = previous {
            points.push([x, last]);
        }
        points.push([x, y]);
        previous = Some(y);
    }
    if points.len() > 1 {
        shape = shape.stroke(points, 1.6, p.accent);
    }
    let dot = height(stats.ping_ms);
    shape = shape.line([W - 2.0, dot], [W, dot], 4.0, LineCap::Round, p.mention);
    let tick = |label: String| text(label).font(TICKING).color(p.muted);
    let plot = row()
        .w_full()
        .h(height_pt - 38.0)
        .gap(6.0)
        .child(canvas(shape.view_box(W, H)).grow(1.0).h_full())
        .child(
            col()
                .h_full()
                .items_end()
                .child(tick(top.to_string()))
                .child(el().grow(1.0))
                .children((!compact).then(|| tick((top / 2).to_string())))
                .children((!compact).then(|| el().grow(1.0)))
                .child(tick("0".to_owned())),
        );
    let start = if span < Duration::from_secs(60) {
        format!("{}s ago", span.as_secs())
    } else {
        let ago = u64::try_from(span.as_millis()).unwrap_or_default();
        today.clock(today.now_ms().saturating_sub(ago))
    };
    base.child(plot).child(el().grow(1.0)).child(
        row()
            .w_full()
            .child(tick(start))
            .child(el().grow(1.0))
            .child(tick("Now".to_owned())),
    )
}
