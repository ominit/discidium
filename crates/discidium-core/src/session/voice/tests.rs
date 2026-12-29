use discidium_replay::{FakeDiscord, FakeVoice, Recording};

use super::super::tests::{WAIT, config, connected, wait_for};
use super::*;
use crate::{Decision, Middleware};

mod lifecycle;

const GUILD: GuildId = GuildId::new(2_000);
const LOUNGE: ChannelId = ChannelId::new(2_201);

#[derive(Default)]
pub(in crate::session) struct Ears {
    frames: Mutex<Option<UnboundedSender<Frame>>>,
}

impl CallAudio for Ears {
    fn send_to(&self, frames: UnboundedSender<Frame>) {
        *self.frames.lock().unwrap() = Some(frames);
    }

    fn hear(&self, _heard: Heard) {}

    fn leave(&self, _user: UserId) {}
}

pub(in crate::session) fn voice_states(fake: &FakeDiscord) -> Vec<Value> {
    fake.sent()
        .into_iter()
        .filter(|payload| payload["op"] == 4)
        .map(|payload| payload["d"].clone())
        .collect()
}

fn my_state(fake: &FakeDiscord, session: Option<&str>, channel: Option<ChannelId>) {
    fake.dispatch(
        "VOICE_STATE_UPDATE",
        json!({
            "guild_id": GUILD, "channel_id": channel, "user_id": "1000",
            "session_id": session, "mute": false, "deaf": false,
        }),
    );
}

async fn in_call(fake: &FakeDiscord) -> (Session, UnboundedReceiver<ClientEvent>, String) {
    let (session, mut events) = connected(fake, AccountKind::User).await;
    let id = session
        .shared
        .gateway_session
        .lock()
        .unwrap()
        .clone()
        .unwrap();
    session.join_call(Some(GUILD), LOUNGE, false, false, Arc::new(Ears::default()));
    let watched = session.clone();
    wait_for(&mut events, |_| {
        watched
            .call()
            .is_some_and(|call| call.status == Status::Connected)
    })
    .await;
    (session, events, id)
}

#[tokio::test]
async fn joins_mutes_and_leaves() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events, _) = in_call(&fake).await;
    assert!(*session.shared.line.in_call.borrow());
    session.silence_call(true, false);
    session.silence_call(true, false);
    session.leave_call();
    assert_eq!(session.call(), None);
    assert!(!*session.shared.line.in_call.borrow());
    assert!(
        fake.wait_until(WAIT, |fake| voice_states(fake).len() >= 3)
            .await
    );
    let join = |channel: Value, mute: bool| {
        json!({
            "guild_id": "2000", "channel_id": channel, "self_mute": mute,
            "self_deaf": false, "self_video": false, "flags": 2,
        })
    };
    assert_eq!(
        voice_states(&fake),
        [
            join(json!("2201"), false),
            join(json!("2201"), true),
            join(Value::Null, false),
        ]
    );
}

#[tokio::test]
async fn follows_a_move_to_another_channel() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let voice = FakeVoice::start().await.unwrap();
    let (session, mut events, id) = in_call(&fake).await;
    let other = ChannelId::new(2_199);
    my_state(&fake, Some(&id), Some(other));
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::CallChanged)
    })
    .await;
    fake.dispatch(
        "VOICE_SERVER_UPDATE",
        json!({"guild_id": GUILD, "channel_id": other, "token": "new", "endpoint": voice.url()}),
    );
    let watched = session.clone();
    wait_for(&mut events, |_| {
        watched
            .call()
            .is_some_and(|call| call.channel == other && call.status == Status::Connected)
    })
    .await;
}

#[tokio::test]
async fn ends_when_kicked_or_when_you_join_from_another_device() {
    for (elsewhere, why) in [
        (None, CallEnd::Disconnected),
        (Some("phone"), CallEnd::JoinedElsewhere),
    ] {
        let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
        let (session, mut events, id) = in_call(&fake).await;
        match elsewhere {
            Some(other) => my_state(&fake, Some(other), Some(LOUNGE)),
            None => my_state(&fake, Some(&id), None),
        }
        wait_for(
            &mut events,
            |event| matches!(event, ClientEvent::CallEnded(end) if *end == why),
        )
        .await;
        assert_eq!(session.call(), None);
    }
}

#[derive(Default)]
struct Witness {
    session: OnceLock<Session>,
    called_from: Mutex<Vec<Option<ChannelId>>>,
}

impl Middleware for Witness {
    fn name(&self) -> &str {
        "witness"
    }

    fn outbound(&self, outbound: &mut Outbound) -> Decision {
        if let Outbound::Gateway(Command::Raw {
            op: VOICE_STATE, ..
        }) = outbound
        {
            let call = self.session.get().unwrap().call();
            let channel = call.map(|call| call.channel);
            self.called_from.lock().unwrap().push(channel);
        }
        Decision::Continue
    }
}

#[tokio::test]
async fn is_ready_for_the_answer_before_asking_to_join() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let witness = Arc::new(Witness::default());
    let config = config(&fake, AccountKind::User);
    config
        .middleware
        .set([Arc::<Witness>::clone(&witness) as Arc<dyn Middleware>]);
    let session = Session::start(config).unwrap();
    assert!(witness.session.set(session.clone()).is_ok());
    session.join_call(Some(GUILD), LOUNGE, false, false, Arc::new(Ears::default()));
    session.leave_call();
    assert_eq!(*witness.called_from.lock().unwrap(), [Some(LOUNGE), None]);
}

#[test]
fn voice_server_addresses_keep_the_channel() {
    assert_eq!(
        server_url("region1.discord.media:443/123"),
        "wss://region1.discord.media:443/123/"
    );
}

#[test]
fn only_the_region_is_shown_from_discord_media_addresses() {
    for (url, expected) in [
        ("wss://c-enam123.discord.media:443/123", Some("enam")),
        ("wss://us-east17.discord.media/", Some("us-east")),
        ("wss://voice.example.org/123", None),
        ("wss://other.example.discord.media/", None),
    ] {
        assert_eq!(region(url).as_deref(), expected);
    }
}

#[test]
fn ping_history_keeps_five_minutes_and_resets_on_reconnect() {
    let mut call = CallState {
        guild: Some(GUILD),
        channel: LOUNGE,
        status: Status::Connected,
        region: None,
        stats: None,
        pings: Arc::default(),
        privacy_code: None,
        muted: false,
        deafened: false,
    };
    let start = Instant::now();
    let stats = Stats {
        at: start,
        ping_ms: 5,
        average_ms: 5,
        responses: 1,
        outbound_loss: None,
        sent: 0,
        received: 0,
    };
    assert!(call.record(stats));
    let earlier = call.clone();
    for second in 1..=305 {
        assert!(!call.record(Stats {
            at: start + Duration::from_secs(second),
            ..stats
        }));
    }
    assert_eq!(earlier.pings.len(), 1);
    assert_eq!(call.pings.len(), 301);
    assert_eq!(
        call.pings.front(),
        Some(&(start + Duration::from_secs(5), 5))
    );
    call.reset_media();
    assert!(call.pings.is_empty());
    assert_eq!(call.ping_ms(), None);
}
