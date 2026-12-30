use super::*;

#[test]
fn mixes_ready_apps_without_waiting_for_silent_ones_or_clipping_stereo() {
    let (mut first, mut left) = raw_ring(SAMPLES * 2);
    let (mut second, mut right) = raw_ring(SAMPLES * 2);
    let mut frame = [0.0; SAMPLES];
    first.push_slice(&[0.75, -0.75].repeat(SAMPLES / 2));
    second.push_slice(&[0.5; SAMPLES]);
    assert!(mix([&mut left, &mut right].into_iter(), &mut frame));
    assert_eq!(&frame[..4], &[1.0, -0.25, 1.0, -0.25]);
    first.push_slice(&[0.25; SAMPLES]);
    second.push_slice(&[0.5; SAMPLES / 2]);
    frame.fill(0.0);
    assert!(mix([&mut left, &mut right].into_iter(), &mut frame));
    assert_eq!(frame, [0.25; SAMPLES]);
    assert!(!mix([&mut left, &mut right].into_iter(), &mut frame));
    assert_eq!(right.available(), SAMPLES / 2);
}
