use super::*;

#[test]
fn queued_blocks_include_the_age_of_the_resampler_history() {
    let (mut samples, mut queue) = RingBuffer::new(3);
    let mut capture = Capture::new(RATE);
    let before = StreamInstant::new(1, 0);
    let pressed = StreamInstant::new(2, 0);
    for _ in 0..BLOCK {
        capture.feed(0.5, before, &mut samples);
    }
    for _ in 0..2 * BLOCK {
        capture.feed(0.0, pressed, &mut samples);
    }
    assert!(queue.pop().unwrap().start < pressed);
    let mixed = queue.pop().unwrap();
    assert!(mixed.start < pressed);
    assert!(mixed.samples.iter().any(|s| *s > 0.0));
    let fresh = queue.pop().unwrap();
    assert!(fresh.start >= pressed);
    assert!(fresh.samples.iter().all(|s| *s == 0.0));
}
