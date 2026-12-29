use discidium_replay::{FakeDiscord, Recording};
use serde_json::{Value, json};

use super::super::tests::{WAIT, connected, wait_for};
use super::super::voice::tests::{Ears, voice_states};
use super::*;
use crate::voice::Status;

const DM: ChannelId = ChannelId::new(5_000);
const GROUP: ChannelId = ChannelId::new(5_100);
const ADA: UserId = UserId::new(1_001);
const GRACE: UserId = UserId::new(1_002);

fn posts(fake: &FakeDiscord) -> Vec<(String, Value)> {
    fake.requests()
        .into_iter()
        .filter(|request| request.method == "POST")
        .map(|request| (request.path, request.body.unwrap_or_default()))
        .collect()
}

fn connects(fake: &FakeDiscord) -> Vec<Value> {
    fake.sent()
        .into_iter()
        .filter(|payload| payload["op"] == 13)
        .map(|payload| payload["d"]["channel_id"].clone())
        .collect()
}

fn join(session: &Session, channel: ChannelId) {
    session.join_call(None, channel, false, false, Arc::new(Ears::default()));
}

async fn until(events: &mut UnboundedReceiver<ClientEvent>, mut done: impl FnMut() -> bool) {
    if !done() {
        wait_for(events, |_| done()).await;
    }
}

async fn joined(session: &Session, events: &mut UnboundedReceiver<ClientEvent>) {
    until(events, || {
        session
            .call()
            .is_some_and(|call| call.status == Status::Connected)
    })
    .await;
}

fn asked(event: &ClientEvent) -> Option<Result<bool, CallRefusal>> {
    let ClientEvent::CallAnswer { answer, .. } = event else {
        return None;
    };
    Some(answer.clone())
}

#[tokio::test]
async fn rings_everyone_once_the_call_exists() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.ask_to_call(DM);
    let answer = wait_for(&mut events, |event| asked(event).is_some()).await;
    assert_eq!(asked(&answer), Some(Ok(true)));
    assert_eq!(fake.requests().last().unwrap().path, "/channels/5000/call");

    session.ring_when_connected(DM);
    assert!(posts(&fake).is_empty());
    join(&session, DM);
    joined(&session, &mut events).await;
    assert!(fake.wait_until(WAIT, |fake| !posts(fake).is_empty()).await);
    until(&mut events, || {
        let cache = session.cache();
        cache
            .call(DM)
            .is_some_and(|call| call.ringing.contains_key(&ADA))
    })
    .await;

    fake.dispatch(
        "CALL_CREATE",
        json!({"channel_id": DM, "message_id": "99", "ringing": []}),
    );
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Gateway(event) if matches!(event.as_ref(), Event::CallCreate(_)))
    })
    .await;
    let ring = (
        "/channels/5000/call/ring".to_owned(),
        json!({"recipients": null}),
    );
    assert_eq!(posts(&fake), [ring]);
}

#[tokio::test]
async fn asks_before_calling_a_person_but_not_a_group() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.ask_to_call(GROUP);
    let answer = wait_for(&mut events, |event| asked(event).is_some()).await;
    assert_eq!(asked(&answer), Some(Ok(true)));
    assert!(fake.requests().is_empty());

    for (status, body, wanted) in [
        (200, json!({"ringable": false}), Ok(false)),
        (
            403,
            json!({"message": "no", "code": 50_013}),
            Err(CallRefusal::NotAllowed),
        ),
    ] {
        let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
        fake.respond("GET", "/channels/5000/call", status, body);
        let (session, mut events) = connected(&fake, AccountKind::User).await;
        session.ask_to_call(DM);
        let answer = wait_for(&mut events, |event| asked(event).is_some()).await;
        assert_eq!(asked(&answer), Some(wanted));
    }
}

#[tokio::test]
async fn hanging_up_early_forgets_the_ring() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.ring_when_connected(DM);
    join(&session, DM);
    session.leave_call();
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Gateway(event) if matches!(event.as_ref(), Event::CallDelete(_)))
    })
    .await;
    assert!(posts(&fake).is_empty());
    assert!(session.cache().call(DM).is_none());
}

#[tokio::test]
async fn rings_and_stops_ringing_one_person() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    join(&session, GROUP);
    joined(&session, &mut events).await;
    let rung = |session: &Session| {
        let cache = session.cache();
        cache
            .call(GROUP)
            .is_some_and(|call| call.ringing.contains_key(&GRACE))
    };
    session.ring(GROUP, GRACE);
    until(&mut events, || rung(&session)).await;
    session.stop_ringing(GROUP, GRACE);
    until(&mut events, || !rung(&session)).await;
    let only = json!({"recipients": ["1002"]});
    assert_eq!(
        posts(&fake),
        [
            ("/channels/5100/call/ring".to_owned(), only.clone()),
            ("/channels/5100/call/stop-ringing".to_owned(), only),
        ]
    );
}

#[tokio::test]
async fn declining_only_stops_your_own_ring() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    fake.call_from("1001", "5000");
    until(&mut events, || session.cache().is_ringing_me(DM)).await;
    session.decline_call(DM);
    until(&mut events, || !session.cache().is_ringing_me(DM)).await;
    assert!(session.cache().call(DM).is_some());
    assert_eq!(
        posts(&fake),
        [("/channels/5000/call/stop-ringing".to_owned(), json!({}))]
    );
}

#[tokio::test]
async fn learns_about_calls_that_started_before_it_connected() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.call_from("1001", "5000");
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    until(&mut events, || session.cache().is_ringing_me(DM)).await;
    assert_eq!(session.cache().in_voice(DM), BTreeSet::from([ADA]));
}

#[tokio::test]
async fn looks_for_a_call_once_per_connection() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.find_call(DM);
    session.find_call(DM);
    session.find_call(ChannelId::new(2_101));
    session.find_call(GROUP);
    assert!(
        fake.wait_until(WAIT, |fake| connects(fake).len() == 2)
            .await
    );
    session.find_call(DM);
    fake.dispatch("RESUMED", Value::Null);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Connection(ConnectionState::Connected))
    })
    .await;
    session.find_call(DM);
    assert!(
        fake.wait_until(WAIT, |fake| connects(fake).len() == 3)
            .await
    );
    assert_eq!(
        connects(&fake),
        [json!("5000"), json!("5100"), json!("5000")]
    );
}

#[tokio::test]
async fn moves_from_a_private_call_to_a_server_and_back() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let lounge = ChannelId::new(2_201);
    let guild = Some(GuildId::new(2_000));
    for (guild, channel) in [(None, DM), (guild, lounge), (None, GROUP), (None, DM)] {
        session.join_call(guild, channel, false, false, Arc::new(Ears::default()));
        joined(&session, &mut events).await;
        assert_eq!(session.call().unwrap().channel, channel);
        let me = UserId::new(1_000);
        let places = [DM, GROUP, lounge]
            .into_iter()
            .filter(|place| session.cache().in_voice(*place).contains(&me));
        assert_eq!(places.collect::<Vec<_>>(), [channel]);
    }
}

#[tokio::test]
async fn an_old_goodbye_does_not_end_a_new_call() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    join(&session, DM);
    joined(&session, &mut events).await;
    session.leave_call();
    join(&session, GROUP);
    let event = wait_for(&mut events, |event| {
        matches!(event, ClientEvent::CallEnded(_))
            || session
                .call()
                .is_some_and(|call| call.status == Status::Connected)
    })
    .await;
    assert!(!matches!(event, ClientEvent::CallEnded(_)));
    assert_eq!(session.call().unwrap().channel, GROUP);
}

#[tokio::test]
async fn catches_up_after_the_connection_comes_back() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    join(&session, DM);
    joined(&session, &mut events).await;
    let resumed =
        |event: &ClientEvent| matches!(event, ClientEvent::Connection(ConnectionState::Connected));
    fake.dispatch("RESUMED", Value::Null);
    wait_for(&mut events, resumed).await;
    assert_eq!(voice_states(&fake).len(), 1);

    session.shared.with_call(|call| *call = None);
    fake.dispatch("RESUMED", Value::Null);
    assert!(
        fake.wait_until(WAIT, |fake| voice_states(fake).len() == 2)
            .await
    );
    assert_eq!(voice_states(&fake)[1]["channel_id"], Value::Null);
    until(&mut events, || session.cache().call(DM).is_none()).await;
}

#[tokio::test]
async fn a_new_session_rejoins_the_call() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    join(&session, DM);
    joined(&session, &mut events).await;
    let recording = Recording::demo();
    let ready = recording
        .dispatches()
        .find(|dispatch| dispatch["t"] == "READY")
        .unwrap();
    fake.hold_joins();
    fake.dispatch("READY", ready["d"].clone());
    assert!(
        fake.wait_until(WAIT, |fake| voice_states(fake).len() == 2)
            .await
    );
    assert_eq!(voice_states(&fake)[1]["channel_id"], "5000");
    assert_eq!(session.call().unwrap().status, Status::Connecting);
    assert!(!*session.shared.line.in_call.borrow());
    fake.release_joins();
    joined(&session, &mut events).await;
    assert!(*session.shared.line.in_call.borrow());
}

#[tokio::test]
async fn bots_never_call_anyone() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::Bot).await;
    assert!(!session.capabilities().calls);
    session.ask_to_call(DM);
    session.find_call(DM);
    session.load_history(DM);
    assert!(
        fake.wait_until(WAIT, |fake| fake
            .requests()
            .iter()
            .any(|request| request.path.contains("messages")))
            .await
    );
    assert!(connects(&fake).is_empty());
    assert!(
        fake.requests()
            .iter()
            .all(|request| request.path != "/channels/5000/call")
    );
}
