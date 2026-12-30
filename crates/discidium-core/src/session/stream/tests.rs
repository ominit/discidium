use discidium_replay::{FakeDiscord, Recording};
use discidium_voice::{Frame, Heard};
use serde_json::Value;

use super::super::tests::{WAIT, connected, wait_for};
use super::*;

const GUILD: GuildId = GuildId::new(2_000);
const LOUNGE: ChannelId = ChannelId::new(2_201);
const ADA: UserId = UserId::new(1_001);
const GRACE: UserId = UserId::new(1_002);
const KEY: &str = "guild:2000:2201:1002";
const FULL: f64 = 1280.0 * 720.0;

struct Silent;

impl CallAudio for Silent {
    fn send_to(&self, _frames: UnboundedSender<Frame>) {}

    fn hear(&self, _heard: Heard) {}

    fn leave(&self, _user: UserId) {}
}

#[derive(Default)]
struct Eyes(Mutex<BTreeMap<Feed, usize>>);

impl CallVideo for Eyes {
    fn see(&self, feed: Feed, frame: Encoded) {
        let mut seen = self.0.lock().unwrap();
        assert!(frame.keyframe || seen.contains_key(&feed));
        *seen.entry(feed).or_default() += 1;
    }
}

struct Viewer {
    fake: FakeDiscord,
    session: Session,
    events: UnboundedReceiver<ClientEvent>,
    eyes: Arc<Eyes>,
}

impl Viewer {
    async fn joined() -> Self {
        let mut viewer = Self::gateway_only().await;
        viewer.fake.release_joins();
        wait_for(&mut viewer.events, |_| {
            viewer
                .session
                .call()
                .is_some_and(|call| call.status == Status::Connected && call.privacy_code.is_some())
        })
        .await;
        viewer
    }

    async fn gateway_only() -> Self {
        let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
        fake.hold_joins();
        let (session, mut events) = connected(&fake, AccountKind::User).await;
        let eyes = Arc::<Eyes>::default();
        session.show_video_on(Arc::<Eyes>::clone(&eyes));
        session.join_call(Some(GUILD), LOUNGE, false, false, Arc::new(Silent));
        wait_for(&mut events, |_| session.shared.call_session().is_some()).await;
        Self {
            fake,
            session,
            events,
            eyes,
        }
    }

    fn watch(&self) {
        self.session.watch_stream(GRACE, Arc::new(Silent));
    }

    async fn stage(&mut self, wanted: StreamStage) {
        let reached = tokio::time::timeout(WAIT, async {
            loop {
                let Some(stream) = self.session.stream() else {
                    panic!("stream disappeared while waiting for {wanted:?}");
                };
                if stream.stage == wanted {
                    return;
                }
                assert!(!stream.stage.is_over(), "wanted {wanted:?}, got {stream:?}");
                self.events.recv().await.unwrap();
            }
        })
        .await;
        assert!(
            reached.is_ok(),
            "waiting for {wanted:?}, stream: {:?}, call: {:?}, requests: {:?}",
            self.session.stream(),
            self.session.call().map(|call| call.status),
            self.asked(&[WATCH, STOP]),
        );
    }

    async fn sees(&self, feed: Feed) {
        let start = tokio::time::Instant::now();
        let seen = |eyes: &Eyes| eyes.0.lock().unwrap().get(&feed).copied().unwrap_or(0);
        let before = seen(&self.eyes);
        while seen(&self.eyes) < before + 3 {
            assert!(start.elapsed() < WAIT, "no picture from {feed:?}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn asked(&self, wanted: &[u8]) -> Vec<Value> {
        let sent = self.fake.sent();
        sent.into_iter()
            .filter(|payload| wanted.iter().any(|op| payload["op"] == *op))
            .collect()
    }

    fn show(&self, feeds: &[Feed]) {
        let feeds = feeds.iter().map(|feed| (*feed, FULL)).collect();
        self.session.show_feeds(&feeds);
    }
}

#[tokio::test]
async fn cameras_arrive_only_while_they_are_shown() {
    let viewer = Viewer::joined().await;
    let camera = Feed::Camera(ADA);
    viewer.show(&[camera]);
    viewer.sees(camera).await;
    assert_eq!(viewer.session.camera(ADA), Some(Camera::On));
    assert!(viewer.asked(&[WATCH]).is_empty());
}

#[tokio::test]
async fn watches_a_stream_and_stops() {
    let mut viewer = Viewer::gateway_only().await;
    viewer.watch();
    viewer.show(&[Feed::Stream(GRACE)]);
    viewer.stage(StreamStage::Live).await;
    viewer.sees(Feed::Stream(GRACE)).await;
    let state = viewer.session.stream().unwrap();
    assert_eq!((state.owner, state.channel), (GRACE, LOUNGE));
    viewer.session.stop_watching();
    assert_eq!(viewer.session.stream(), None);
    assert!(
        viewer
            .fake
            .wait_until(WAIT, |_| viewer.asked(&[WATCH, STOP]).len() == 2)
            .await
    );
    assert_eq!(
        viewer.asked(&[WATCH, STOP]),
        [
            json!({ "op": 20, "d": { "stream_key": KEY } }),
            json!({ "op": 19, "d": { "stream_key": KEY } }),
        ]
    );
}

#[tokio::test]
async fn going_live_and_stopping_leaves_the_watched_stream_running() {
    let mut viewer = Viewer::joined().await;
    viewer.watch();
    viewer.show(&[Feed::Stream(GRACE)]);
    viewer.stage(StreamStage::Live).await;
    assert!(viewer.session.set_broadcast(true));
    let session = viewer.session.clone();
    wait_for(&mut viewer.events, |_| {
        session
            .broadcast()
            .is_some_and(|s| s.stage == StreamStage::Live)
    })
    .await;
    viewer.sees(Feed::Stream(GRACE)).await;
    assert!(session.set_broadcast(false));
    assert!(session.broadcast().is_none());
    assert!(
        viewer
            .fake
            .wait_until(WAIT, |_| !viewer.asked(&[STOP]).is_empty())
            .await
    );
    viewer.sees(Feed::Stream(GRACE)).await;
    assert_eq!(session.stream().unwrap().stage, StreamStage::Live);
    assert_eq!(
        viewer.asked(&[STOP]),
        [json!({
            "op": 19, "d": {"stream_key": "guild:2000:2201:1000"}
        })]
    );
}

#[tokio::test]
async fn says_why_a_stream_cannot_be_watched() {
    let mut viewer = Viewer::gateway_only().await;
    for (reason, refusal) in [
        ("stream_full", Refusal::Full),
        ("unauthorized", Refusal::NotAllowed),
        ("something_new", Refusal::Other),
    ] {
        viewer.fake.refuse_streams(Some(reason));
        viewer.watch();
        viewer.stage(StreamStage::Refused(refusal)).await;
    }
    viewer.session.stop_watching();
    assert!(viewer.asked(&[STOP]).is_empty(), "nothing to stop");
}

#[tokio::test]
async fn follows_pauses_moves_and_the_end() {
    let mut viewer = Viewer::gateway_only().await;
    viewer.watch();
    viewer.show(&[Feed::Stream(GRACE)]);
    viewer.stage(StreamStage::Live).await;
    let update = |paused: bool| json!({ "stream_key": KEY, "paused": paused, "viewer_ids": ["1000", "1003"] });
    viewer.fake.dispatch("STREAM_UPDATE", update(true));
    viewer.stage(StreamStage::Paused).await;
    assert_eq!(viewer.session.stream().unwrap().viewers, 2);
    viewer.fake.dispatch("STREAM_UPDATE", update(false));
    viewer.stage(StreamStage::Live).await;

    let server =
        |endpoint: Value| json!({ "stream_key": KEY, "token": "moved", "endpoint": endpoint });
    viewer
        .fake
        .dispatch("STREAM_SERVER_UPDATE", server(Value::Null));
    viewer.stage(StreamStage::Connecting).await;
    let url = viewer.fake.stream_voice().url();
    viewer
        .fake
        .dispatch("STREAM_SERVER_UPDATE", server(json!(url)));
    viewer.stage(StreamStage::Live).await;
    viewer.sees(Feed::Stream(GRACE)).await;

    let end = |key: &str| json!({ "stream_key": key, "reason": "stream_ended" });
    viewer
        .fake
        .dispatch("STREAM_DELETE", end("guild:2000:2201:1003"));
    viewer.fake.dispatch("STREAM_DELETE", end(KEY));
    viewer.stage(StreamStage::Ended).await;
}

#[tokio::test]
async fn a_new_gateway_session_asks_to_watch_again() {
    let mut viewer = Viewer::gateway_only().await;
    viewer.watch();
    viewer.stage(StreamStage::Live).await;
    let recording = Recording::demo();
    let ready = recording
        .dispatches()
        .find(|dispatch| dispatch["t"] == "READY")
        .unwrap();
    viewer.fake.dispatch("READY", ready["d"].clone());
    assert!(
        viewer
            .fake
            .wait_until(WAIT, |_| viewer.asked(&[WATCH]).len() == 2)
            .await
    );
    viewer.stage(StreamStage::Live).await;
}

#[tokio::test]
async fn leaving_the_call_ends_the_stream() {
    let mut viewer = Viewer::gateway_only().await;
    viewer.watch();
    viewer.stage(StreamStage::Live).await;
    viewer.session.leave_call();
    assert_eq!(viewer.session.stream(), None);
    viewer.watch();
    assert_eq!(viewer.session.stream(), None, "not in a call");
}

#[tokio::test]
async fn bots_never_ask_for_video() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::Bot).await;
    session.show_video_on(Arc::<Eyes>::default());
    session.join_call(Some(GUILD), LOUNGE, false, false, Arc::new(Silent));
    let watched = session.clone();
    wait_for(&mut events, |_| {
        watched
            .call()
            .is_some_and(|call| call.status == Status::Connected)
    })
    .await;
    session.watch_stream(GRACE, Arc::new(Silent));
    assert_eq!(session.stream(), None);
    assert_eq!(fake.call_voice().video_state(1_000), Value::Null);
}

#[tokio::test]
async fn partial_stream_answers_expire_only_on_the_current_deadline() {
    let viewer = Viewer::gateway_only().await;
    let shared = &viewer.session.shared;
    let mut stream = Stream::new(shared, KEY.parse().unwrap(), Some(Arc::new(Silent)));
    for event in [
        StreamEvent::Create(
            serde_json::from_value(json!({"stream_key":KEY, "rtc_server_id":"42"})).unwrap(),
        ),
        StreamEvent::Server(
            serde_json::from_value(
                json!({"stream_key":KEY, "token":"demo","endpoint":"localhost"}),
            )
            .unwrap(),
        ),
        StreamEvent::Server(
            serde_json::from_value(json!({"stream_key":KEY, "token":"demo","endpoint":null}))
                .unwrap(),
        ),
    ] {
        let old = stream.turn;
        stream.restart(shared);
        stream.update(&event);
        assert!(!stream.expire(old));
        assert_eq!(stream.stage, StreamStage::Connecting);
        assert!(stream.expire(stream.turn));
        assert_eq!(stream.stage, StreamStage::Refused(Refusal::NoAnswer));
        assert!(!stream.expire(stream.turn));
    }
}

#[tokio::test]
async fn losing_a_live_endpoint_starts_one_new_deadline() {
    let mut viewer = Viewer::gateway_only().await;
    viewer.watch();
    viewer.stage(StreamStage::Live).await;
    let shared = &viewer.session.shared;
    let key = KEY.parse().unwrap();
    let first = shared
        .with_stream(key, |stream| {
            assert!(!stream.expire(stream.turn));
            stream.turn
        })
        .unwrap();
    let lost = StreamEvent::Server(
        serde_json::from_value(json!({
            "stream_key":KEY, "token":"demo","endpoint":null
        }))
        .unwrap(),
    );
    heard(shared, &lost);
    let waiting = shared.with_stream(key, |stream| stream.turn).unwrap();
    assert_ne!(first, waiting);
    heard(shared, &lost);
    shared
        .with_stream(key, |stream| {
            assert!(!stream.expire(first));
            assert!(stream.expire(waiting));
        })
        .unwrap();
}
