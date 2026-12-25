use discidium_core::voice::Status as Line;
use discidium_update::Exit;

use super::*;

const LOUNGE: ChannelId = ChannelId::new(2201);
const ADA: ChannelId = ChannelId::new(5000);

fn started_in(dir: &tempfile::TempDir) -> Harness {
    let folder = Some(dir.path().to_owned());
    let mut h = Harness::build_in(Recording::demo(), None, folder);
    h.frames_until(connected);
    h
}

fn updated(mut h: Harness) -> Harness {
    h.change_with_tx(|state, tx| state.updating.restart(Exit::Relaunch, tx));
    let mut h = h.restart();
    h.frames_until(connected);
    h
}

fn in_call(rt: &Runtime<State>, channel: ChannelId) -> bool {
    rt.state
        .call_here()
        .is_some_and(|call| call.channel == channel && call.status == Line::Connected)
}

fn stays_out(h: &mut Harness) {
    for _ in 0..30 {
        h.rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(h.state().call().is_none());
}

fn fake(h: &Harness) -> &FakeDiscord {
    h.state().backend.replay.as_ref().unwrap()
}

fn rings(h: &Harness) -> usize {
    let requests = fake(h).requests().into_iter();
    requests
        .filter(|request| request.path.ends_with("/call/ring"))
        .count()
}

fn in_the_lounge(dir: &tempfile::TempDir) -> Harness {
    let mut h = started_in(dir);
    h.click("guild-2000");
    h.click("channel-2201");
    h.frames_until(|rt| in_call(rt, LOUNGE));
    h
}

fn talking_to_ada(dir: &tempfile::TempDir) -> Harness {
    let mut h = started_in(dir);
    h.click("channel-5000");
    h.click("start-call");
    h.frames_until(|rt| in_call(rt, ADA));
    h
}

#[test]
fn an_update_returns_to_the_call_once_and_leaves_the_screen_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = updated(in_the_lounge(&dir));
    h.frames_until(|rt| in_call(rt, LOUNGE));
    let client = h.state().client().unwrap();
    assert_eq!((client.place, client.channel), (Place::Home, None));

    h.change(State::leave_voice);
    stays_out(&mut h);
    let mut h = h.restart();
    h.frames_until(connected);
    stays_out(&mut h);
}

#[test]
fn closing_the_app_ends_the_call_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = in_the_lounge(&dir).restart();
    h.frames_until(connected);
    stays_out(&mut h);
}

#[test]
fn a_call_left_long_ago_is_not_joined() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = in_the_lounge(&dir);
    h.change_with_tx(|state, tx| state.updating.restart(Exit::Quit, tx));
    h.change(State::quit);
    let file = dir.path().join("last-call.json");
    let mut last: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    last["left_ms"] = json!(unix_ms() - 180_000);
    std::fs::write(&file, last.to_string()).unwrap();
    let mut h = started_in(&dir);
    stays_out(&mut h);
    assert!(!file.exists());
}

#[test]
fn a_direct_call_that_is_still_going_on_is_joined_without_ringing() {
    let dir = tempfile::tempdir().unwrap();
    let h = talking_to_ada(&dir);
    fake(&h).join_call("1001", "5000");
    let before = rings(&h);
    let mut h = updated(h);
    h.frames_until(|rt| in_call(rt, ADA));
    assert_eq!(rings(&h), before);
    assert_eq!(h.state().client().unwrap().channel, None);
}

#[test]
fn a_direct_call_that_ended_is_not_started_again() {
    let dir = tempfile::tempdir().unwrap();
    let h = talking_to_ada(&dir);
    let before = rings(&h);
    let mut h = updated(h);
    stays_out(&mut h);
    fake(&h).call_from("1001", "5000");
    h.frames_until(|rt| rt.find("incoming-5000").is_some());
    stays_out(&mut h);
    assert_eq!(rings(&h), before);
}
