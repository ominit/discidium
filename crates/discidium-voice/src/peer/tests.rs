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

#[test]
fn ping_measures_the_media_path_even_without_sending_audio() {
    let mut now = Instant::now();
    let mut client = Peer::new(now, Purpose::Call);
    let mut server = Peer::new(now, Purpose::Stream);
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

    let mut result = Vec::new();
    let delay = Duration::from_millis(2);
    for step in 0..1200 {
        let (from, to, src, dst) = if step % 2 == 0 {
            (&mut client, &mut server, local, remote)
        } else {
            (&mut server, &mut client, remote, local)
        };
        from.advance(now).unwrap();
        loop {
            match from.poll().unwrap() {
                Step::Wait(_) => break,
                Step::Send(data) => to.receive(now + delay, src, dst, &data).unwrap(),
                Step::Stats(stats) => {
                    assert_eq!(src, local);
                    assert_eq!(stats.outbound_loss, None);
                    assert!(stats.responses > 0);
                    result.push((stats.ping_ms, stats.average_ms));
                }
                Step::Connected => {}
                Step::Disconnected | Step::Heard(_) | Step::Video { .. } => unreachable!(),
            }
        }
        now += delay;
    }
    assert_eq!(result, [(4, 4), (4, 4)]);
}
