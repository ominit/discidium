use discidium_model::UserId;
use discidium_voice::{Codec, Encoded};

use super::*;
use crate::Matrix;
use crate::decode::Decoder;

fn solid(width: u32, height: u32) -> Picture {
    let pixels = usize::try_from(width * height).unwrap();
    let pairs = usize::try_from(width.div_ceil(2) * height.div_ceil(2)).unwrap();
    Picture {
        width,
        height,
        turn: Turn::Upright,
        matrix: Matrix::Bt601,
        full_range: false,
        planes: [vec![88; pixels], [64, 192].repeat(pairs)],
    }
}

fn decode(decoder: &mut Decoder, frame: VideoFrame) -> Picture {
    let encoded = Encoded {
        user: UserId::new(1),
        codec: Codec::Vp8,
        turn: Turn::Upright,
        keyframe: frame.keyframe,
        data: frame.data,
    };
    let picture = decoder.decode(&encoded, false).unwrap().unwrap();
    assert_eq!((picture.width, picture.height), (frame.width, frame.height));
    picture
}

#[test]
fn keyframes_follow_the_video_clock_requests_and_resizes() {
    let mut encoder = Encoder::default();
    let mut decoder = Decoder::default();
    let start = u32::MAX - 1_000;
    for (elapsed, width, forced, keyframe) in [
        (0, 64, false, true),
        (3_000, 64, false, false),
        (6_000, 64, true, true),
        (180_000, 64, false, false),
        (186_000, 64, false, true),
        (189_000, 48, false, true),
        (192_000, 48, false, false),
    ] {
        let time = start.wrapping_add(elapsed);
        let frame = encoder
            .encode(&solid(width, 32), time, forced)
            .unwrap()
            .unwrap();
        assert_eq!(frame.time, time);
        assert_eq!(frame.keyframe, keyframe);
        if frame.keyframe {
            decoder = Decoder::default();
        }
        let picture = decode(&mut decoder, frame);
        assert_eq!((picture.width, picture.height), (width, 32));
    }
}

#[test]
fn cropping_odd_edges_keeps_the_nv12_row_strides() {
    let mut source = solid(65, 33);
    for row in source.planes[0].as_chunks_mut::<65>().0 {
        row[64] = 220;
    }
    for row in source.planes[1].as_chunks_mut::<66>().0 {
        row[64..].fill(128);
    }
    let frame = Encoder::default()
        .encode(&source, 0, false)
        .unwrap()
        .unwrap();
    let picture = decode(&mut Decoder::default(), frame);
    assert_eq!((picture.width, picture.height), (64, 32));
    assert!(picture.planes[0].iter().all(|y| y.abs_diff(88) < 5));
    for pair in picture.planes[1].as_chunks::<2>().0 {
        assert!(pair[0].abs_diff(64) < 5);
        assert!(pair[1].abs_diff(192) < 5);
    }
}

#[test]
fn large_sources_fit_within_720p_without_stretching() {
    assert_eq!(size(1920, 1080), (1280, 720));
    assert_eq!(size(1080, 1920), (720, 1280));
    assert_eq!(size(1024, 1024), (720, 720));
    let mut source = solid(2560, 64);
    for y in source.planes[0].iter_mut().step_by(2) {
        *y = 168;
    }
    let frame = Encoder::default()
        .encode(&source, 0, false)
        .unwrap()
        .unwrap();
    let picture = decode(&mut Decoder::default(), frame);
    assert_eq!((picture.width, picture.height), (1280, 32));
    assert!(picture.planes[0].iter().all(|y| y.abs_diff(128) < 5));
}

#[test]
fn invalid_sources_are_rejected_before_scaling() {
    let mut encoder = Encoder::default();
    for plane in [0, 1] {
        let mut source = solid(1920, 16);
        source.planes[plane].pop();
        assert!(encoder.encode(&source, 0, false).is_err());
    }
    for (width, height) in [(0, 0), (1, 16), (16, 1), (u32::MAX, u32::MAX)] {
        let source = Picture {
            width,
            height,
            ..solid(16, 16)
        };
        assert!(encoder.encode(&source, 0, false).is_err());
    }
}
