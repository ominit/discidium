use super::*;
use crate::BLOCK;

fn second_by_second(ring: Ring, seconds: usize) -> Vec<f32> {
    let mut ringing = Ringing::new(ring);
    let mut heard = Vec::new();
    for _ in 0..seconds * RATE as usize / BLOCK {
        let mut block = [0.0; BLOCK * 2];
        ringing.mix(&mut block);
        heard.extend(block);
    }
    heard
}

#[test]
fn rings_keep_going_with_pauses_and_never_clip() {
    for ring in [Ring::Incoming, Ring::Outgoing] {
        let heard = second_by_second(ring, 12);
        let last: Vec<f32> = heard[heard.len() - 6 * RATE as usize..].to_vec();
        assert!(last.iter().any(|sample| sample.abs() > 0.05), "{ring:?}");
        assert!(heard.iter().all(|sample| sample.abs() < 0.3), "{ring:?}");
        let quiet = heard
            .chunks(RATE as usize)
            .any(|half| half.iter().all(|sample| *sample == 0.0));
        assert!(quiet, "{ring:?}");
    }
}

#[test]
fn a_ring_is_added_to_what_is_already_playing() {
    let mut alone = [0.0; BLOCK * 2];
    let mut over = [0.1; BLOCK * 2];
    Ringing::new(Ring::Incoming).mix(&mut alone);
    Ringing::new(Ring::Incoming).mix(&mut over);
    for (alone, over) in alone.iter().zip(over) {
        assert!((over - alone - 0.1).abs() < 1e-6);
    }
}
