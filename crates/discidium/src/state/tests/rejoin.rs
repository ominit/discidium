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
    h.change_with_tx(|state, tx| state.restart(Exit::Relaunch, tx));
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
    h.change_with_tx(|state, tx| state.restart(Exit::Quit, tx));
    h.change(State::quit);
    let file = dir.path().join("last-call.json");
    let mut last: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    last["1000"]["left_ms"] = json!(unix_ms() - 180_000);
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

const STUDY: ChannelId = ChannelId::new(2202);

fn second_server(h: &Harness) -> Arc<FakeDiscord> {
    let mut recording = Recording::demo();
    for entry in &mut recording.entries {
        if let discidium_replay::Entry::GatewayReceived { payload } = entry
            && payload["t"] == "READY"
        {
            payload["d"]["user"] = json!({"id":"1009", "username":"other"});
            payload["d"]["guilds"][0]["channels"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"2202", "type":2, "name":"Study", "parent_id":"2200"}));
        }
    }
    Arc::new(h._tokio.block_on(FakeDiscord::start(&recording)).unwrap())
}

fn saved(token: &str) -> SavedAccount {
    SavedAccount {
        account: Account {
            kind: AccountKind::User,
            token: token.to_owned(),
        },
        name: None,
        picture: None,
    }
}

fn park_second(h: &Harness) {
    h.state()
        .windows
        .parked_mut()
        .push(saved("MTAwOQ.saved").into());
}

fn open_second(h: &mut Harness) -> Runtime<State> {
    let replay = second_server(h);
    let first = h.rt.state.backend.replay.replace(replay);
    let (_, app) = h.change(|state| state.account_window(0)).unwrap();
    h.rt.state.backend.replay = first;
    let mut other = app
        .headless_runtime_with_on_ready(crate::placement::DEFAULT_SIZE, rune::Env::new(true, 1.0));
    h.frames_until(|_| {
        other.frame(1.0 / 60.0);
        connected(&mut other)
    });
    other
}

fn in_the_study(h: &mut Harness) -> Runtime<State> {
    park_second(h);
    let mut other = open_second(h);
    other.update(|state, _| state.enter_voice(STUDY));
    h.frames_until(|_| {
        other.frame(1.0 / 60.0);
        in_call(&other, STUDY)
    });
    other
}

#[test]
fn an_update_from_the_pop_out_restores_each_call_and_its_mute_settings() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = in_the_lounge(&dir);
    let mut other = in_the_study(&mut h);

    h.change(State::toggle_deafen);
    other.update(|state, tx| {
        state.toggle_microphone();
        state.restart(Exit::Quit, tx);
    });
    other.request_close();
    let mut h = h.restart();
    h.frames_until(|rt| in_call(rt, LOUNGE));
    park_second(&h);
    assert_eq!(h.state().parked_calls(), [0]);
    let mut other = open_second(&mut h);
    h.frames_until(|rt| {
        other.frame(1.0 / 60.0);
        in_call(&other, STUDY) && in_call(rt, LOUNGE)
    });

    let main = h.state().audio_settings();
    assert!(!main.muted && main.deafened);
    let study = other.state.audio_settings();
    assert!(study.muted && !study.deafened);
    let join = &super::voice::voice_states(&other)[0];
    assert_eq!(join["channel_id"], "2202");
    assert_eq!(join["self_mute"], true);
    assert_eq!(join["self_deaf"], false);

    other.request_close();
    assert!(h.state().parked_calls().is_empty());
    h.change(State::quit);
    assert!(!dir.path().join("last-call.json").exists());
}

#[test]
fn a_parked_call_waits_for_its_own_account_after_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = started_in(&dir);
    let mut other = in_the_study(&mut h);

    h.change_with_tx(|state, tx| state.restart(Exit::Relaunch, tx));
    h.change(State::quit);
    other.request_close();
    let mut h = h.restart();
    h.frames_until(connected);
    assert!(h.state().call().is_none());
    park_second(&h);
    h.rt.state.backend.replay = Some(second_server(&h));
    h.change(|state| state.switch_account(0));
    h.frames_until(|rt| in_call(rt, STUDY));
    assert!(h.state().parked_calls().is_empty());
}

#[test]
fn loading_accounts_reopens_only_the_parked_windows_with_calls() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = in_the_lounge(&dir);
    let mut other = in_the_study(&mut h);
    other.update(|state, tx| state.restart(Exit::Relaunch, tx));
    other.request_close();
    h.change(State::quit);

    let mut rt = crate::headless::open(Backend {
        data_dir: Some(dir.path().to_owned()),
        ..crate::headless::offline(h._tokio.handle().clone())
    });
    rt.state.backend.replay = h.state().backend.replay.clone();
    rt.state.receive(Inbox::StoredAccounts(Some(vec![
        saved("first"),
        saved("MTAwMA.saved"),
        saved("MTAwMQ.saved"),
        saved("MTAwOQ.saved"),
    ])));
    assert_eq!(rt.state.windows.saved().len(), 4);
    let parked = rt.state.windows.parked();
    assert_eq!(parked.len(), 1);
    assert_eq!(parked[0].saved, saved("MTAwMQ.saved"));
}
