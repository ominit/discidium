use super::*;

const SPS: &[u8] = &[0x67, 1, 2, 3];
const PPS: &[u8] = &[0x68, 4];

fn packet(sequence: u64, time: u64, marker: bool, payload: &[u8]) -> Packet {
    Packet {
        sequence,
        time,
        marker,
        codec: Codec::H264,
        turn: None,
        payload: payload.into(),
    }
}

fn aggregate(units: &[&[u8]]) -> Vec<u8> {
    let mut payload = vec![0x78];
    for unit in units {
        payload.extend(u16::try_from(unit.len()).unwrap().to_be_bytes());
        payload.extend(*unit);
    }
    payload
}

fn keyframe(first: u64, time: u64) -> Vec<Packet> {
    vec![
        packet(first, time, false, &aggregate(&[SPS, PPS])),
        packet(first + 1, time, false, &[0x7C, 0x85, 10, 11]),
        packet(first + 2, time, true, &[0x7C, 0x45, 12]),
    ]
}

fn delta(sequence: u64, time: u64) -> Packet {
    packet(sequence, time, true, &[0x41, 20, 21])
}

fn joined(units: &[&[u8]]) -> Vec<u8> {
    units
        .iter()
        .flat_map(|unit| [&[0, 0, 0, 1], *unit].concat())
        .collect()
}

fn frames(assembly: &mut Assembly, now: Instant) -> Vec<(bool, Vec<u8>)> {
    std::iter::from_fn(|| assembly.pop(now))
        .map(|frame| (frame.keyframe, frame.data))
        .collect()
}

fn key_data() -> Vec<u8> {
    joined(&[SPS, PPS, &[0x65, 10, 11, 12]])
}

#[test]
fn puts_reordered_packets_back_together() {
    let now = Instant::now();
    let mut assembly = Assembly::default();
    let mut packets = keyframe(10, 100);
    packets.push(delta(13, 200));
    packets.reverse();
    let mut seen = Vec::new();
    for packet in packets {
        assembly.push(packet);
        seen.extend(frames(&mut assembly, now));
    }
    assert_eq!(
        seen,
        [(true, key_data()), (false, joined(&[&[0x41, 20, 21]]))]
    );
}

#[test]
fn starts_at_a_keyframe_and_asks_for_one() {
    let now = Instant::now();
    let mut assembly = Assembly::default();
    assembly.push(delta(5, 50));
    assert!(frames(&mut assembly, now).is_empty());
    assert!(assembly.wants_keyframe(now));
    assert!(!assembly.wants_keyframe(now));
    assert_eq!(assembly.due(), Some(now + ASK_AGAIN));
    assert!(assembly.wants_keyframe(now + ASK_AGAIN));
    assert!(!assembly.wants_keyframe(now + ASK_AGAIN * 2));
    for packet in keyframe(6, 60) {
        assembly.push(packet);
    }
    assert_eq!(frames(&mut assembly, now), [(true, key_data())]);
    assert!(!assembly.wants_keyframe(now + ASK_AGAIN * 9));
}

#[test]
fn waits_for_a_missing_packet_before_asking_again() {
    let now = Instant::now();
    let mut assembly = Assembly::default();
    for packet in keyframe(1, 10) {
        assembly.push(packet);
    }
    frames(&mut assembly, now);
    assembly.push(delta(5, 30));
    assert!(frames(&mut assembly, now).is_empty());
    assert!(!assembly.wants_keyframe(now));
    assert_eq!(assembly.due(), Some(now + PATIENCE));
    assembly.push(delta(4, 20));
    assert_eq!(frames(&mut assembly, now).len(), 2);
    assert_eq!(assembly.due(), None);
}

#[test]
fn skips_ahead_to_a_later_keyframe() {
    let now = Instant::now();
    let mut assembly = Assembly::default();
    for packet in keyframe(1, 10) {
        assembly.push(packet);
    }
    frames(&mut assembly, now);
    assembly.push(delta(5, 30));
    assert!(frames(&mut assembly, now).is_empty());
    assert!(assembly.wants_keyframe(now + PATIENCE));
    for packet in keyframe(9, 40) {
        assembly.push(packet);
    }
    assert_eq!(frames(&mut assembly, now), [(true, key_data())]);
    assembly.push(delta(4, 20));
    assert!(frames(&mut assembly, now).is_empty());
    assembly.push(delta(12, 50));
    assert_eq!(frames(&mut assembly, now).len(), 1);
}

#[test]
fn never_starts_inside_a_keyframe() {
    let now = Instant::now();
    let mut assembly = Assembly::default();
    let mut packets = keyframe(1, 10);
    let start = packets.remove(0);
    for packet in packets {
        assembly.push(packet);
    }
    assert!(frames(&mut assembly, now).is_empty());
    assembly.push(start);
    assert_eq!(frames(&mut assembly, now), [(true, key_data())]);
}

#[test]
fn padding_between_frames_is_skipped() {
    let now = Instant::now();
    let mut assembly = Assembly::default();
    for packet in keyframe(1, 10) {
        assembly.push(packet);
    }
    assembly.push(packet(4, 10, false, &[]));
    assembly.push(delta(5, 20));
    assert_eq!(frames(&mut assembly, now).len(), 2);
}

#[test]
fn a_flood_without_a_keyframe_stays_bounded() {
    let mut assembly = Assembly::default();
    for sequence in 0..3 * MOST_PACKETS as u64 {
        assembly.push(delta(sequence, sequence));
    }
    assert!(assembly.waiting.len() <= MOST_PACKETS);
    let large = vec![0x41; 1 << 20];
    for sequence in 0..64 {
        assembly.push(packet(1 << 20 | sequence, sequence, true, &large));
    }
    assert!(assembly.bytes <= MOST_BYTES + large.len());
}

#[test]
fn reads_vp8_and_remembers_the_rotation() {
    let now = Instant::now();
    let mut assembly = Assembly::default();
    let vp8 = |sequence, marker, turn, payload: &[u8]| Packet {
        turn,
        codec: Codec::Vp8,
        ..packet(sequence, sequence, marker, payload)
    };
    assembly.push(vp8(1, true, Some(Turn::Right), &[0x10, 0x00, 7, 8]));
    assembly.push(vp8(2, true, None, &[0x10, 0x01, 9]));
    let first = assembly.pop(now).unwrap();
    assert_eq!((first.keyframe, first.turn), (true, Turn::Right));
    assert_eq!(first.data, [0, 7, 8]);
    let second = assembly.pop(now).unwrap();
    assert_eq!((second.keyframe, second.turn), (false, Turn::Right));
    assert_eq!(second.data, [1, 9]);
}

#[test]
fn asks_less_often_while_keyframes_do_not_help() {
    let start = Instant::now();
    let mut assembly = Assembly::default();
    let mut asked = 0;
    for tick in 0..100 {
        let now = start + Duration::from_millis(100) * tick;
        if assembly.wants_keyframe(now) {
            asked += 1;
            let first = u64::from(tick) * 10 + 1;
            for packet in keyframe(first, first) {
                assembly.push(packet);
            }
            assert_eq!(frames(&mut assembly, now).len(), 1);
            assembly.await_keyframe();
        }
    }
    assert_eq!(asked, 5);
}
