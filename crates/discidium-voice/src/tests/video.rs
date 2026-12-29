use std::collections::BTreeMap;

use discidium_replay::{FakeCamera, Trouble, VideoCodec};
use serde_json::json;

use super::*;

const CHANNEL: u64 = 2_103;
const ADA: UserId = UserId::new(1_001);
const ME: u64 = 1_002;
const FULL: f64 = 1280.0 * 720.0;

async fn watching(server: &FakeVoice) -> (Person, FakeCamera) {
    let camera = server.camera(ADA.get(), CHANNEL);
    let mut me = join(server, ME);
    me.connected_with_code().await;
    me.show(FULL);
    camera.show(8, 6);
    (me, camera)
}

impl Person {
    fn show(&self, pixels: f64) {
        self.voice.ask(Ask::Show(BTreeMap::from([(ADA, pixels)])));
    }

    async fn sees(&mut self) -> Encoded {
        self.until(|event| match event {
            VoiceEvent::Seen(frame) => Some(frame),
            VoiceEvent::Status(_)
            | VoiceEvent::Heard(_)
            | VoiceEvent::Camera { .. }
            | VoiceEvent::Left(_)
            | VoiceEvent::Stats(_)
            | VoiceEvent::PrivacyCode(_)
            | VoiceEvent::Lost { .. } => None,
        })
        .await
    }

    async fn camera_is(&mut self, wanted: Camera) {
        self.until(|event| {
            let changed = VoiceEvent::Camera {
                user: ADA,
                camera: wanted,
            };
            (event == changed).then_some(())
        })
        .await;
    }

    async fn sees_many(&mut self, frames: usize) -> usize {
        let mut keyframes = 0;
        for _ in 0..frames {
            keyframes += usize::from(self.sees().await.keyframe);
        }
        keyframes
    }

    async fn settles(&mut self, server: &FakeVoice) -> u64 {
        timeout(WAIT, async {
            loop {
                let asked = server.keyframe_requests();
                if self.sees_many(5).await == 0 && server.keyframe_requests() == asked {
                    return asked;
                }
            }
        })
        .await
        .unwrap()
    }
}

async fn eventually(mut done: impl FnMut() -> bool) {
    timeout(WAIT, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_camera_starts_with_a_whole_keyframe() {
    let server = FakeVoice::start().await.unwrap();
    let (mut me, _camera) = watching(&server).await;
    me.camera_is(Camera::On).await;
    let first = me.sees().await;
    assert_eq!((first.user, first.codec), (ADA, Codec::H264));
    assert!(first.keyframe);
    assert_eq!(first.data[..5], [0, 0, 0, 1, 0x67]);
    me.settles(&server).await;
    assert_eq!(
        server.video_state(ME)["video_ssrc"],
        0,
        "says it sends no video"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_and_shuffled_packets_are_repaired() {
    let server = FakeVoice::start().await.unwrap();
    let (mut me, _camera) = watching(&server).await;
    let before = me.settles(&server).await;
    server.trouble(Trouble {
        drop_every: Some(13),
        shuffle: true,
        ..Trouble::default()
    });
    assert_eq!(me.sees_many(30).await, 0);
    assert_eq!(server.keyframe_requests(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn asks_for_a_keyframe_when_repairs_are_lost_too() {
    let server = FakeVoice::start().await.unwrap();
    let (mut me, _camera) = watching(&server).await;
    let before = me.settles(&server).await;
    server.trouble(Trouble {
        drop_every: Some(9),
        drop_repairs: true,
        ..Trouble::default()
    });
    eventually(|| server.keyframe_requests() > before).await;
    server.trouble(Trouble::default());
    me.until(|event| matches!(event, VoiceEvent::Seen(frame) if frame.keyframe).then_some(()))
        .await;
    me.settles(&server).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn video_off_screen_is_not_sent() {
    let server = FakeVoice::start().await.unwrap();
    let (mut me, _camera) = watching(&server).await;
    me.sees().await;
    let ssrc = |wants: &serde_json::Value| {
        let wants = wants.as_object().unwrap();
        let mut names = wants.keys().filter(|name| name.parse::<u32>().is_ok());
        names.next().unwrap().clone()
    };
    let wants = server.wants(ME);
    let video = ssrc(&wants);
    assert_eq!(
        wants,
        json!({ "any": 100, &video: 100, "pixelCounts": { &video: FULL } })
    );
    me.voice.ask(Ask::Show(BTreeMap::new()));
    eventually(|| server.wants(ME) == json!({ "any": 100, &video: 0 })).await;
    while me.events.try_recv().is_ok() {}
    tokio::time::sleep(Duration::from_millis(300)).await;
    while let Ok(event) = me.events.try_recv() {
        assert!(!matches!(event, VoiceEvent::Seen(_)));
    }
    me.show(160.0 * 90.0);
    eventually(|| server.wants(ME)[&video] == 25).await;
    assert!(me.sees().await.keyframe);
}

#[tokio::test(flavor = "multi_thread")]
async fn cameras_pause_stop_and_start_again() {
    let server = FakeVoice::start().await.unwrap();
    let (mut me, camera) = watching(&server).await;
    me.sees().await;
    camera.pause();
    me.camera_is(Camera::Paused).await;
    camera.show(8, 6);
    me.camera_is(Camera::On).await;
    assert!(me.sees().await.keyframe);
    camera.stop();
    me.camera_is(Camera::Off).await;
    camera.show(4, 4);
    me.camera_is(Camera::On).await;
    assert!(me.sees().await.keyframe);
    drop(camera);
    me.until(|event| (event == VoiceEvent::Left(ADA)).then_some(()))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn other_codecs_and_large_frames_arrive_whole() {
    let server = FakeVoice::start().await.unwrap();
    let camera = server.camera(ADA.get(), CHANNEL);
    let mut me = join(&server, ME);
    me.connected_with_code().await;
    me.show(FULL);
    let mut frame: Vec<u8> = (0..20_000u32).map(|byte| byte.to_le_bytes()[0]).collect();
    frame[0] = 0x10;
    let deadline = Instant::now() + WAIT;
    loop {
        assert!(Instant::now() < deadline);
        camera.send(VideoCodec::Vp8, frame.clone());
        tokio::time::sleep(Duration::from_millis(50)).await;
        let seen = std::iter::from_fn(|| me.events.try_recv().ok()).find_map(|event| match event {
            VoiceEvent::Seen(seen) => Some(seen),
            VoiceEvent::Status(_)
            | VoiceEvent::Heard(_)
            | VoiceEvent::Camera { .. }
            | VoiceEvent::Left(_)
            | VoiceEvent::Stats(_)
            | VoiceEvent::PrivacyCode(_)
            | VoiceEvent::Lost { .. } => None,
        });
        if let Some(seen) = seen {
            assert_eq!((seen.codec, seen.keyframe), (Codec::Vp8, true));
            assert_eq!(seen.data, frame);
            return;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_has_its_own_encryption_group_and_sound() {
    const SERVER: u64 = 7_001;
    let server = FakeVoice::start().await.unwrap();
    let streamer = server.camera(ADA.get(), SERVER - 1);
    let mut me = enter(Config {
        server: SERVER,
        channel: ChannelId::new(7_002),
        purpose: Purpose::Stream,
        ..config(&server, ME)
    });
    me.connected_with_code().await;
    me.show(FULL);
    streamer.show(8, 6);
    assert!(me.sees().await.keyframe);
    let mut pace = interval(Duration::from_millis(20));
    let deadline = Instant::now() + WAIT;
    loop {
        assert!(Instant::now() < deadline);
        pace.tick().await;
        streamer.play(b"game sounds".to_vec());
        let heard = std::iter::from_fn(|| me.events.try_recv().ok())
            .any(|event| matches!(event, VoiceEvent::Heard(heard) if heard.opus == b"game sounds"));
        if heard {
            return;
        }
    }
}
