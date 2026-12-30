use discidium_replay::FakeVoice;
use serde_json::json;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::unbounded_channel;
use tokio_tungstenite::{WebSocketStream, accept_async};

use super::*;
use crate::signal::Assignment;
use crate::tests::config;

async fn join(call: &mut Call<'_>, events: &mut UnboundedReceiver<VoiceEvent>) {
    let (_frames, frames) = unbounded_channel();
    let (_asks, asks) = unbounded_channel();
    let mut inputs = Inputs { frames, asks };
    let ready = async {
        let mut connected = false;
        let mut encrypted = false;
        while !connected || !encrypted {
            let event = events.recv().await.unwrap();
            connected |= event == VoiceEvent::Status(Status::Connected);
            encrypted |= matches!(event, VoiceEvent::PrivacyCode(Some(_)));
        }
    };
    tokio::select! {
        result = call.drive(&mut inputs) => panic!("{result:?}"),
        () = ready => {}
    }
}

async fn wait_for_camera(server: &FakeVoice, ssrc: u32) {
    while server.video_state(1001)["video_ssrc"] != ssrc {
        sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn only_a_negotiated_publisher_can_send_encrypted_vp8() {
    let server = FakeVoice::start().await.unwrap();
    let ada = config(&server, 1001);
    let grace = config(&server, 1002);
    let (a, mut first) = unbounded_channel();
    let (b, mut second) = unbounded_channel();
    let video = Outgoing::default();
    let other = Outgoing::default();
    let mut sender = Call::new(&ada, &a, &video);
    let mut receiver = Call::new(&grace, &b, &other);
    let mut data = vec![0x10, 0, 0, 0x9d, 0x01, 0x2a, 0x40, 0, 0x30, 0];
    data.resize(12_000, 0x53);
    assert!(sender.dave.encrypt_video(&data).is_none());

    timeout(Duration::from_secs(10), async {
        tokio::join!(
            join(&mut sender, &mut first),
            join(&mut receiver, &mut second)
        );
        let encrypted = sender.dave.encrypt_video(&data).unwrap();
        assert_ne!(encrypted, data);
        assert_eq!(
            receiver.dave.decrypt_video(ada.user, &encrypted),
            Some(data.clone())
        );

        let frame = VideoFrame {
            width: 64,
            height: 48,
            fps: 15,
            time: 90_000,
            keyframe: true,
            data,
        };
        sender.peer.assign(Some(Assignment {
            audio: sender.peer.ssrc(),
            video: 50,
            rtx: Some(91),
            quality: 100,
            rid: "100".to_owned(),
        }));
        sender
            .handle(Signal::VideoCodec("H264".into()))
            .await
            .unwrap();
        assert!(!video.send(frame.clone()));
        sender
            .handle(Signal::VideoCodec("VP8".into()))
            .await
            .unwrap();
        assert!(video.send(frame));
        sender.publish(video.next().await.unwrap()).await;
        wait_for_camera(&server, 50).await;
        video.stop();
        assert!(video.next().await.is_none());
        sender.stop_video().await;
        wait_for_camera(&server, 0).await;
    })
    .await
    .unwrap();
}

const HELLO: Signal = Signal::Hello { interval_ms: 5_000 };
const WAIT: Duration = Duration::from_secs(10);

async fn gateway(call: &mut Call<'_>) -> WebSocketStream<TcpStream> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let url = format!("ws://{}/", listener.local_addr().unwrap());
    let accept = async {
        let (stream, _) = listener.accept().await.unwrap();
        accept_async(stream).await.unwrap()
    };
    let (link, socket) = tokio::join!(call.config.transport.websocket(&url), accept);
    call.connecting = None;
    call.greet(link.unwrap()).await.unwrap();
    socket
}

async fn expired(call: &mut Call<'_>) -> End {
    let (_frames, frames) = unbounded_channel();
    let (_asks, asks) = unbounded_channel();
    let mut inputs = Inputs { frames, asks };
    timeout(WAIT, call.drive(&mut inputs))
        .await
        .unwrap()
        .unwrap_err()
}

#[tokio::test]
async fn an_upgrade_needs_hello_and_the_expected_voice_reply() {
    let server = FakeVoice::start().await.unwrap();
    let ada = config(&server, 1001);
    let (events, _received) = unbounded_channel();
    let video = Outgoing::default();
    for (resume, signals) in [
        (false, vec![]),
        (false, vec![HELLO, Signal::Resumed]),
        (false, vec![HELLO, Signal::Ready(None), Signal::Ready(None)]),
        (true, vec![HELLO]),
        (true, vec![Signal::Resumed]),
    ] {
        let mut call = Call::new(&ada, &events, &video);
        if resume {
            let remote = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            call.media = Some(open_media(remote.local_addr().unwrap()).await.unwrap());
            call.connected = true;
        }
        let _socket = gateway(&mut call).await;
        let deadline = call.handshake_due.unwrap();
        for signal in signals {
            call.handle(signal).await.unwrap();
        }
        call.handle(Signal::HeartbeatAck).await.unwrap();
        assert_eq!(call.handshake_due, Some(deadline));
        call.failures = LINK_TRIES;
        call.handshake_due = Some(Instant::now());
        assert!(matches!(expired(&mut call).await, End::Closed { .. }));
        assert!(call.handshake_due.is_none());
        assert!(call.link.is_none());
    }
}

#[tokio::test]
async fn resuming_during_media_setup_does_not_extend_its_deadline() {
    let server = FakeVoice::start().await.unwrap();
    let ada = config(&server, 1001);
    let (events, _received) = unbounded_channel();
    let video = Outgoing::default();
    let mut call = Call::new(&ada, &events, &video);
    timeout(WAIT, async {
        let link = opened(&mut call.connecting).await.unwrap();
        call.connecting = None;
        call.greet(link).await.unwrap();
        while call.media.is_none() {
            let message = next_message(&mut call.link).await;
            call.receive(message).await.unwrap();
        }
    })
    .await
    .unwrap();
    assert!(call.handshake_due.is_none());
    let due = call.media_due.unwrap();
    call.relink(None, String::new()).unwrap();
    let _socket = gateway(&mut call).await;
    call.handle(HELLO).await.unwrap();
    call.handle(Signal::Resumed).await.unwrap();
    assert!(call.handshake_due.is_none());
    assert_eq!(call.media_due, Some(due));
    assert!(!call.connected);
    call.media_due = Some(Instant::now());
    assert!(matches!(expired(&mut call).await, End::MediaLate));
}

#[tokio::test]
async fn resume_replays_current_sender_and_subscriptions_and_checks_media() {
    let server = FakeVoice::start().await.unwrap();
    let ada = config(&server, 1001);
    let user = UserId::new(1002);
    let _camera = server.camera(user.get(), ada.channel.get());
    let (events, mut received) = unbounded_channel();
    let video = Outgoing::default();
    let mut call = Call::new(&ada, &events, &video);
    timeout(WAIT, join(&mut call, &mut received)).await.unwrap();
    assert!(call.media_due.is_none());
    let ssrc = call.peer.ssrc();
    let camera = signal::camera(call.peer.assignment().unwrap(), ada.purpose, 64, 48, 30);
    call.publishing = Some((64, 48, 30));
    call.watch(
        user,
        vec![Layer {
            ssrc: 50,
            rtx: 51,
            quality: 100,
            active: true,
        }],
    )
    .await
    .unwrap();
    let before = call.wants.clone();
    call.relink(None, String::new()).unwrap();
    call.speak(&Frame {
        opus: b"hello".to_vec(),
        time: 960,
        level: -20,
        voice: true,
    })
    .await
    .unwrap();
    call.obey(Ask::Show(BTreeMap::from([(user, 4_000.0)])))
        .await;
    assert_eq!(call.wants, before);

    let remote = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    call.media = Some(open_media(remote.local_addr().unwrap()).await.unwrap());
    for stopped in [false, false, true] {
        if call.link.is_some() {
            call.relink(None, String::new()).unwrap();
        }
        if stopped {
            video.stop();
        }
        let mut socket = gateway(&mut call).await;
        call.handle(Signal::Resumed).await.unwrap();
        assert!(!video.is_available());
        if stopped {
            call.obey(Ask::Show(BTreeMap::new())).await;
        }
        call.handle(HELLO).await.unwrap();
        assert!(video.is_available());
        let (video_state, wants) = if stopped {
            (signal::no_camera(ssrc), json!({"any": 100, "50": 0}))
        } else {
            (
                camera.clone(),
                json!({"any": 100, "50": 25, "pixelCounts": {"50": 4_000.0}}),
            )
        };
        for expected in [
            signal::resume(&ada, call.sequence),
            signal::speaking(ssrc, ada.purpose, true),
            video_state,
            json!({"op": 15, "d": wants}).to_string(),
        ] {
            let next = timeout(WAIT, socket.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(next, Message::text(expected));
        }
        assert!(call.media_due.is_some());
        if stopped {
            call.media_due = Some(Instant::now());
            assert!(matches!(expired(&mut call).await, End::MediaLate));
        }
    }
}
