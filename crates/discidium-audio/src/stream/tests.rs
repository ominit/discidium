use super::*;

#[test]
fn encodes_twenty_milliseconds_of_stereo_without_a_speech_gate() {
    let mut encoder = StreamEncoder::new().unwrap();
    let mut decoder = opus::Decoder::new(RATE, Channels::Stereo).unwrap();
    let mut pcm = [0.0; StreamEncoder::SAMPLES];
    let silent = encoder.encode(&pcm, 0).unwrap();
    assert_eq!(silent.level, -127);
    assert_eq!(
        decoder.decode_float(&silent.opus, &mut pcm, false).unwrap(),
        960
    );

    for (i, [left, right]) in pcm.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        *left = (std::f32::consts::TAU * i as f32 / 48.0).sin() * 0.5;
        *right = 0.0;
    }
    let frame = encoder.encode(&pcm, 960).unwrap();
    assert_eq!(frame.time, 960);
    assert_eq!(frame.level, -12);
    assert!(!frame.voice);
    assert_eq!(
        decoder.decode_float(&frame.opus, &mut pcm, false).unwrap(),
        960
    );
    let (mut left, mut right) = (0.0, 0.0);
    for [l, r] in pcm.as_chunks::<2>().0 {
        left += l * l;
        right += r * r;
    }
    assert!(left > 1.0 && left > right * 10.0);
}
