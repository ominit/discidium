use discidium_model::UserId;
use discidium_voice::{Codec, Encoded};

use super::*;
use crate::decode::Decoder;
use crate::{FrameRate, Matrix};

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
    let resolution = Resolution::default();
    assert_eq!(size(1920, 1080, resolution), (1280, 720));
    assert_eq!(size(1080, 1920, resolution), (720, 1280));
    assert_eq!(size(1024, 1024, resolution), (720, 720));
    let mut source = solid(2560, 64);
    for y in source.planes[0].iter_mut().step_by(2) {
        *y = 168;
    }
    let frame = Encoder::default()
        .encode(&source, 0, false)
        .unwrap()
        .unwrap();
    assert_eq!(frame.fps, 15);
    let picture = decode(&mut Decoder::default(), frame);
    assert_eq!((picture.width, picture.height), (1280, 32));
    assert!(picture.planes[0].iter().all(|y| y.abs_diff(128) < 5));
}

#[test]
fn presets_preserve_orientation_and_aspect_without_upscaling() {
    for (resolution, long, short) in [
        (Resolution::P480, 854, 480),
        (Resolution::P720, 1280, 720),
        (Resolution::P1080, 1920, 1080),
        (Resolution::P1440, 2560, 1440),
        (Resolution::Source, 4096, 2304),
    ] {
        assert_eq!(size(7680, 4320, resolution), (long, short));
        assert_eq!(size(4320, 7680, resolution), (short, long));
        assert_eq!(size(4096, 3072, resolution), (short * 4 / 3, short));
        assert_eq!(size(320, 180, resolution), (320, 180));
    }
}

#[test]
fn source_keeps_native_dimensions_within_the_decoder_and_vp8_limits() {
    for (width, height) in [(4096, 2304), (3072, 3072), (5120, 1440), (16_382, 576)] {
        assert_eq!(size(width, height, Resolution::Source), (width, height));
        assert_eq!(size(height, width, Resolution::Source), (height, width));
    }
    assert_eq!(size(3074, 3074, Resolution::Source), (2304, 2304));
    assert_eq!(size(16_384, 576, Resolution::Source), (4096, 144));
    assert_eq!(size(576, 16_384, Resolution::Source), (144, 4096));
}

#[test]
fn screen_quality_controls_vp8_and_the_announced_format() {
    assert_eq!(Quality::default().resolution, Resolution::P720);
    assert_eq!(Quality::default().frame_rate, FrameRate::Fps15);
    let source = solid(3201, 41);
    for (resolution, dimensions) in [
        (Resolution::P480, (854, 10)),
        (Resolution::P720, (1280, 16)),
        (Resolution::P1080, (1920, 24)),
        (Resolution::P1440, (2560, 32)),
        (Resolution::Source, (3200, 40)),
    ] {
        for (frame_rate, fps) in [
            (FrameRate::Fps15, 15),
            (FrameRate::Fps30, 30),
            (FrameRate::Fps60, 60),
        ] {
            let mut encoder = Encoder::screen(Quality {
                resolution,
                frame_rate,
            });
            let frame = encoder.encode(&source, 0, false).unwrap().unwrap();
            assert_eq!((frame.width, frame.height), dimensions);
            assert_eq!(frame.fps, fps);
            let config = encoder.vp8.as_ref().unwrap().config();
            assert_eq!(config.fps, fps);
            assert!(config.bitrate_bps <= 2_000_000);
            assert_eq!(config.max_bitrate_bps, 2_000_000);
            decode(&mut Decoder::default(), frame);
        }
    }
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
