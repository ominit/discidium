use std::sync::Arc;
use std::time::{Duration, Instant};

use discidium_core::model::ChannelId;
use discidium_core::voice::{Stats, Status};
use rune::{ElementInfo, Env, HourCycle, Runtime};

use super::*;

const SHORT: (f32, f32) = (720.0, 480.0);
const TALL: (f32, f32) = (1200.0, 760.0);

fn call(status: Status, stats: bool) -> CallState {
    let at = Instant::now();
    let stats = stats.then_some(Stats {
        at,
        ping_ms: 23,
        average_ms: 31,
        responses: 12,
        outbound_loss: Some(0.0),
        sent: 4_000,
        received: 9_000,
    });
    let earlier = at.checked_sub(Duration::from_secs(20)).unwrap();
    CallState {
        guild: None,
        channel: ChannelId::new(1),
        status,
        region: Some(Arc::from("rotterdam")),
        stats,
        pings: Arc::new([(earlier, 48), (at, 23)].into()),
        privacy_code: Some("12345".to_owned()),
        muted: false,
        deafened: false,
    }
}

struct Scene {
    call: CallState,
    problem: Option<&'static str>,
    window: (f32, f32),
}

fn scene(scene: &Scene, _: &mut rune::Cx<Scene>) -> El {
    let shown = Shown {
        call: &scene.call,
        problem: scene.problem,
        today: Today::now(HourCycle::H24),
        debug: false,
        compact: scene.window == SHORT,
    };
    let signal = el()
        .key("call-signal")
        .size(36.0, 36.0)
        .absolute(16.0, scene.window.1 - 108.0);
    el().w_full()
        .h_full()
        .child(signal)
        .child(card(&shown, &Palette::dark()))
}

fn shown(call: CallState, problem: Option<&'static str>, window: (f32, f32)) -> Vec<ElementInfo> {
    let state = Scene {
        call,
        problem,
        window,
    };
    let mut rt = Runtime::new(state, scene, window, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0);
    rt.elements()
}

fn says(elements: &[ElementInfo], wanted: &str) -> bool {
    let mut texts = elements.iter().filter_map(|element| element.text.as_ref());
    texts.any(|text| text == wanted)
}

fn rect(elements: &[ElementInfo], key: &str) -> [f32; 4] {
    let mut keyed = elements.iter();
    keyed
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap()
        .rect
}

#[test]
fn the_status_shows_beside_a_known_region() {
    for (status, words) in [
        (Status::Connected, "Voice connected"),
        (Status::Reconnecting, "Reconnecting"),
    ] {
        let elements = shown(call(status, status == Status::Connected), None, SHORT);
        assert!(says(&elements, words));
        assert!(says(&elements, "rotterdam"));
        let status = elements.iter().find(|element| element.role == "status");
        assert_eq!(status.unwrap().accessible_name.as_deref(), Some(words));
    }
}

#[test]
fn a_problem_leaves_the_actions_in_reach_in_a_short_window() {
    let problem = "Your microphone isn't working: the device was unplugged while it was in use, and nothing else can record right now. Plug it back in or choose another one in the voice settings, then join again.";
    let elements = shown(call(Status::Connected, true), Some(problem), SHORT);
    let alert = elements.iter().find(|element| element.role == "alert");
    let [_, top, _, height] = alert.unwrap().rect;
    let [_, signal, ..] = rect(&elements, "call-signal");
    assert!(top > 0.0);
    for key in ["debug-connection", "copy-connection"] {
        let [_, button, _, tall] = rect(&elements, key);
        assert!(top + height <= button);
        assert!(button + tall <= signal);
    }
    assert!(says(&elements, problem));
}

#[test]
fn the_ping_graph_labels_stay_apart() {
    for (window, count) in [(TALL, 5), (SHORT, 4)] {
        let elements = shown(call(Status::Connected, true), None, window);
        let labels: Vec<_> = elements
            .iter()
            .filter(|element| element.path.contains("ping-graph/") && element.text.is_some())
            .collect();
        assert_eq!(labels.len(), count);
        for (index, one) in labels.iter().enumerate() {
            for other in &labels[index + 1..] {
                let ([ax, ay, aw, ah], [bx, by, bw, bh]) = (one.rect, other.rect);
                let apart = ay + ah <= by || by + bh <= ay || ax + aw <= bx || bx + bw <= ax;
                assert!(apart, "{:?} runs into {:?}", one.text, other.text);
            }
        }
    }
}
