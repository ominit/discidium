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
    let mut peer = Peer::new(Instant::now());
    let offer = peer.offer();
    let lines: Vec<&str> = offer.lines().collect();
    assert_eq!(lines.len(), 20);
    assert_eq!(lines[0], "a=extmap-allow-mixed");
    assert_eq!(lines[1].len(), "a=ice-ufrag:abcd".len());
    assert!(lines[4].starts_with("a=fingerprint:sha-256 "));
    assert_eq!(lines[9], "a=rtpmap:111 opus/48000/2");
    assert_eq!(lines[19], "a=rtpmap:97 rtx/90000");
}
