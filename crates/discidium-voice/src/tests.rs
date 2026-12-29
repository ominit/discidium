use std::time::Duration;

use discidium_replay::FakeVoice;
use tokio::time::{Instant, interval, timeout};

use super::*;

mod video;

const WAIT: Duration = Duration::from_secs(10);

struct Person {
    voice: Voice,
    events: UnboundedReceiver<VoiceEvent>,
    time: u32,
}

pub(super) fn config(server: &FakeVoice, user: u64) -> Config {
    Config {
        transport: Transport::bot().unwrap(),
        url: server.url(),
        server: 2_000,
        channel: ChannelId::new(2_103),
        user: UserId::new(user),
        session: format!("session-{user}"),
        token: "token".to_owned(),
        connection_id: "connection".to_owned(),
        purpose: Purpose::Call,
        video: true,
    }
}

fn join(server: &FakeVoice, user: u64) -> Person {
    enter(config(server, user))
}

fn enter(config: Config) -> Person {
    let (voice, events) = Voice::connect(&Handle::current(), config);
    Person {
        voice,
        events,
        time: 0,
    }
}

impl Person {
    fn say(&mut self, opus: &[u8]) {
        self.time += 960;
        let frame = Frame {
            opus: opus.to_vec(),
            time: self.time,
            level: -20,
            voice: true,
        };
        self.voice.sender().send(frame).unwrap();
    }

    async fn until<T>(&mut self, mut found: impl FnMut(VoiceEvent) -> Option<T>) -> T {
        timeout(WAIT, async {
            loop {
                let event = self.events.recv().await.unwrap();
                assert!(!matches!(event, VoiceEvent::Lost { .. }), "{event:?}");
                if let Some(found) = found(event) {
                    return found;
                }
            }
        })
        .await
        .unwrap()
    }

    async fn connected(&mut self) {
        self.until(|event| (event == VoiceEvent::Status(Status::Connected)).then_some(()))
            .await;
    }

    async fn connected_with_code(&mut self) -> String {
        let mut connected = false;
        let mut code = None;
        self.until(|event| {
            if let VoiceEvent::PrivacyCode(new) = event {
                code = new;
            } else if event == VoiceEvent::Status(Status::Connected) {
                connected = true;
            }
            code.clone().filter(|_| connected)
        })
        .await
    }
}

async fn hears(speaker: &mut Person, listener: &mut Person, words: &str) -> Heard {
    let deadline = Instant::now() + WAIT;
    let mut pace = interval(Duration::from_millis(20));
    loop {
        assert!(Instant::now() < deadline, "never heard {words:?}");
        pace.tick().await;
        speaker.say(words.as_bytes());
        while let Ok(event) = listener.events.try_recv() {
            if let VoiceEvent::Heard(heard) = event
                && heard.opus == words.as_bytes()
            {
                return heard;
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn people_in_a_call_hear_each_other() {
    let server = FakeVoice::start().await.unwrap();
    let mut ada = join(&server, 1_001);
    ada.connected().await;
    let mut grace = join(&server, 1_002);
    grace.connected().await;

    let heard = hears(&mut ada, &mut grace, "hello grace").await;
    assert_eq!(heard.user, UserId::new(1_001));
    assert_eq!(heard.level, Some(-20));
    hears(&mut grace, &mut ada, "hello ada").await;

    let code = |event| match event {
        VoiceEvent::PrivacyCode(code) => code,
        VoiceEvent::Status(_)
        | VoiceEvent::Heard(_)
        | VoiceEvent::Seen(_)
        | VoiceEvent::Camera { .. }
        | VoiceEvent::Left(_)
        | VoiceEvent::Stats(_)
        | VoiceEvent::Lost { .. } => None,
    };
    let mut linus = join(&server, 1_003);
    let linus_code = linus.connected_with_code().await;
    assert_eq!(ada.until(code).await, linus_code, "same verification code");
    hears(&mut linus, &mut ada, "hello everyone").await;
    hears(&mut ada, &mut linus, "hello linus").await;
    hears(&mut grace, &mut linus, "hi").await;

    drop(grace);
    ada.until(|event| (event == VoiceEvent::Left(UserId::new(1_002))).then_some(()))
        .await;
    hears(&mut ada, &mut linus, "still here").await;
    hears(&mut linus, &mut ada, "me too").await;
}
