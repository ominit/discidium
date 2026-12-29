use super::*;

const ANSWER: &str = "m=audio 50007 ICE/SDP\na=fingerprint:sha-256 4A:79:94:16\nc=IN IP4 192.0.2.7\na=rtcp:50007\na=ice-ufrag:h9xU\na=ice-pwd:PhpectKx4aX\na=fingerprint:sha-256 4A:79:94:16\na=candidate:1 1 UDP 4261412862 192.0.2.7 50007 typ host\n";

#[test]
fn reads_the_servers_answer() {
    let answer = Answer::parse(ANSWER).unwrap();
    assert_eq!(answer.address(), "192.0.2.7:50007".parse().unwrap());
    assert_eq!(answer.credentials.ufrag, "h9xU");
    assert_eq!(answer.fingerprint.bytes, [0x4A, 0x79, 0x94, 0x16]);
    assert!(Answer::parse("a=ice-ufrag:h9xU").is_err());
}

#[test]
fn offers_what_chrome_offers() {
    let mut peer = Peer::new(Instant::now(), Purpose::Call);
    let offer = peer.offer();
    let lines: Vec<&str> = offer.lines().collect();
    assert_eq!(lines.len(), 20);
    assert_eq!(lines[0], "a=extmap-allow-mixed");
    assert_eq!(lines[1].len(), "a=ice-ufrag:abcd".len());
    assert!(lines[4].starts_with("a=fingerprint:sha-256 "));
    assert_eq!(lines[9], "a=rtpmap:111 opus/48000/2");
    assert_eq!(lines[19], "a=rtpmap:97 rtx/90000");
}

fn exchange(
    mut now: Instant,
    mut client: Peer,
    mut server: Peer,
    mut deliver: impl FnMut(&mut Vec<Vec<u8>>),
    mut handle: impl FnMut(bool, &mut Peer, Instant, Step),
) {
    let local = "192.0.2.1:4000".parse().unwrap();
    let remote = "192.0.2.2:4000".parse().unwrap();
    let candidate = Candidate::host(remote, Protocol::Udp).unwrap();
    server.rtc.add_local_candidate(candidate.clone());
    let offer = client.rtc.direct_api();
    let mut answer = server.rtc.direct_api();
    answer.set_ice_controlling(false);
    answer.set_remote_ice_credentials(offer.local_ice_credentials());
    answer.set_remote_fingerprint(offer.local_dtls_fingerprint().clone());
    answer.start_dtls(false).unwrap();
    client
        .accept(
            Answer {
                credentials: answer.local_ice_credentials(),
                fingerprint: answer.local_dtls_fingerprint().clone(),
                candidate,
            },
            local,
        )
        .unwrap();

    let mut flight = Vec::<Vec<u8>>::new();
    for step in 0..1200 {
        let (peer, src, dst) = if step % 2 == 0 {
            (&mut client, remote, local)
        } else {
            (&mut server, local, remote)
        };
        let received = std::mem::take(&mut flight);
        for packet in received.into_iter().map(Some).chain([None]) {
            match packet {
                Some(data) => peer.receive(now, src, dst, &data).unwrap(),
                None => peer.advance(now).unwrap(),
            }
            loop {
                match peer.poll().unwrap() {
                    Step::Wait(_) => break,
                    Step::Send(data) => flight.push(data),
                    event @ (Step::Connected
                    | Step::Disconnected
                    | Step::Keyframe
                    | Step::Stats(_)
                    | Step::Heard(_)
                    | Step::Video { .. }) => handle(dst == local, peer, now, event),
                }
            }
        }
        if src == remote {
            deliver(&mut flight);
        }
        now += Duration::from_millis(2);
    }
}

#[test]
fn ping_measures_the_media_path_even_without_sending_audio() {
    let now = Instant::now();
    let client = Peer::new(now, Purpose::Call);
    let server = Peer::new(now, Purpose::Stream);
    let mut result = Vec::new();
    exchange(
        now,
        client,
        server,
        |_| {},
        |local, _, _, event| match event {
            Step::Stats(stats) => {
                assert!(local);
                assert_eq!(stats.outbound_loss, None);
                assert!(stats.responses > 0);
                result.push((stats.ping_ms, stats.average_ms));
            }
            Step::Connected => {}
            Step::Send(_)
            | Step::Disconnected
            | Step::Keyframe
            | Step::Heard(_)
            | Step::Video { .. }
            | Step::Wait(_) => unreachable!(),
        },
    );
    assert_eq!(result, [(4, 4), (4, 4)]);
}

#[test]
fn vp8_uses_the_assigned_stream_and_accepts_feedback() {
    use str0m::format::CodecExtra;
    use str0m::unversioned::{Depacketizer, Vp8Depacketizer};

    for purpose in [Purpose::Call, Purpose::Stream] {
        let now = Instant::now();
        let mut client = Peer::new(now, purpose);
        let mut server = Peer::new(now, Purpose::Stream);
        let mut data = vec![0x10; 15 * VIDEO_PAYLOAD];
        data.extend_from_slice(&[2, 4, 6, 8]);
        assert!(!client.send_video(now, 0, &data));
        client.assign(Some(Assignment {
            audio: 42,
            video: 324,
            rtx: Some(777),
            quality: 100,
            rid: "100".to_owned(),
        }));
        assert_eq!(client.ssrc(), 42);
        assert_eq!(
            client
                .rtc
                .direct_api()
                .stream_tx(&324.into())
                .unwrap()
                .rtx(),
            Some(777.into())
        );
        server.watch(Layer {
            ssrc: 324,
            rtx: 777,
            quality: 100,
            active: true,
        });
        let mut packets = BTreeMap::new();
        let mut requested = false;
        let mut sent = 0_u32;
        let mut repairs = 0;
        let deliver = |flight: &mut Vec<Vec<u8>>| {
            if purpose == Purpose::Call {
                return;
            }
            let is_rtp = |packet: &[u8], pt| matches!(packet, [first, payload, ..] if first >> 6 == 2 && payload & 0x7f == pt);
            flight.retain(|packet| {
                if is_rtp(packet, VP8_RTX) {
                    repairs += 1;
                }
                if !is_rtp(packet, VP8) {
                    return true;
                }
                sent += 1;
                !sent.is_multiple_of(7)
            });
            for pair in flight.as_chunks_mut::<2>().0.iter_mut().skip(1) {
                if pair.iter().all(|packet| is_rtp(packet, VP8)) {
                    pair.swap(0, 1);
                }
            }
        };
        exchange(
            now,
            client,
            server,
            deliver,
            |local, peer, at, event| match event {
                Step::Connected if local => {
                    assert!(peer.send_video(at, 90_000, &data));
                }
                Step::Video { ssrc, packet } => {
                    assert!(!local);
                    assert_eq!(ssrc, 324);
                    assert_eq!(packet.codec, Codec::Vp8);
                    assert_eq!(packet.time, 90_000);
                    assert!(packet.payload.len() <= VIDEO_PAYLOAD);
                    packets.insert(packet.sequence, packet);
                    if packets.len() == 16 {
                        peer.ask_keyframe(ssrc);
                    }
                }
                Step::Keyframe => {
                    assert!(local);
                    requested = true;
                    peer.stop_video();
                }
                Step::Connected | Step::Stats(_) => {}
                Step::Send(_) | Step::Disconnected | Step::Heard(_) | Step::Wait(_) => {
                    unreachable!()
                }
            },
        );
        if purpose == Purpose::Stream {
            assert_eq!(sent, 16);
            assert_eq!(repairs, 2);
        }
        assert!(requested);
        let mut unpack = Vp8Depacketizer::default();
        let mut received = Vec::new();
        let mut next = None;
        for packet in packets.into_values() {
            if let Some(expected) = next {
                assert_eq!(packet.sequence, expected);
            }
            next = Some(packet.sequence + 1);
            unpack
                .depacketize(&packet.payload, &mut received, &mut CodecExtra::None)
                .unwrap();
            assert_eq!(packet.marker, received.len() == data.len());
        }
        assert_eq!(received, data);
    }
}
