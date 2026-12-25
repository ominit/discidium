use discidium_model::UserId;
use discidium_replay::{Card, CardEncoder};

use super::*;

fn encoded(codec: Codec, data: Vec<u8>) -> Encoded {
    Encoded {
        user: UserId::new(1),
        codec,
        turn: Turn::Right,
        keyframe: true,
        data,
    }
}

fn decode(decoder: &mut Decoder, codec: Codec, data: Vec<u8>) -> Picture {
    let encoded = encoded(codec, data);
    decoder.decode(&encoded, false).unwrap().unwrap()
}

fn chroma(card: &Card) -> Vec<u8> {
    let pairs = card.blue.iter().zip(&card.red);
    pairs.flat_map(|(blue, red)| [*blue, *red]).collect()
}

#[test]
fn h264_pictures_come_out_as_they_went_in() {
    let mut encoder = CardEncoder::default();
    let mut decoder = Decoder::default();
    for (tick, columns) in [(1, 8), (2, 8), (3, 8), (700, 5), (701, 5)] {
        let card = Card::draw(columns, 6, tick);
        let (keyframe, data) = encoder.encode(card.clone(), false);
        assert_eq!(keyframe, matches!(tick, 1 | 700));
        let picture = decode(&mut decoder, Codec::H264, data);
        let size = (
            u32::try_from(card.width).unwrap(),
            u32::try_from(card.height).unwrap(),
        );
        assert_eq!((picture.width, picture.height), size);
        assert_eq!(picture.turn, Turn::Right);
        assert_eq!(Card::tick(&picture.planes[0], card.width), tick);
        assert_eq!(picture.planes, [card.luma.clone(), chroma(&card)]);
    }
}

#[test]
fn frames_that_are_waiting_are_decoded_side_by_side() {
    let mut encoder = CardEncoder::default();
    let mut decoder = Decoder::default();
    let mut newest = 0;
    for tick in 1..=20 {
        let (_, data) = encoder.encode(Card::draw(8, 6, tick), false);
        let more = tick % 7 != 0 && tick != 20;
        let picture = decoder.decode(&encoded(Codec::H264, data), more).unwrap();
        let shown = picture.map(|picture| Card::tick(&picture.planes[0], 128));
        assert!(shown.is_none_or(|shown| shown > newest && shown <= tick));
        assert!(more || shown == Some(tick));
        newest = shown.unwrap_or(newest);
    }
}

#[test]
fn a_picture_that_cannot_be_finished_is_a_problem() {
    let (_, mut data) = CardEncoder::default().encode(Card::draw(4, 4, 1), true);
    let slice = data.windows(4).position(|start| start == [0, 0, 1, 0x65]);
    data.truncate(slice.unwrap() + 10);
    let decoded = Decoder::default().decode(&encoded(Codec::H264, data), false);
    assert!(decoded.is_err());
}

#[test]
fn vp8_pictures_with_odd_sizes_are_cropped() {
    let (width, height) = (99, 51);
    let gray = vec![128; 99 * 51 + 2 * 50 * 26];
    let source = vp8_encoder::Picture::from_i420(&gray, width, height).unwrap();
    let config = vp8_encoder::EncoderConfig::new(width, height, 30, 500_000);
    let mut encoder = vp8_encoder::Encoder::new(config).unwrap();
    let frame = encoder.encode(&source, true).unwrap().unwrap();
    let mut decoder = Decoder::default();
    let picture = decode(&mut decoder, Codec::Vp8, frame.data);
    assert_eq!((picture.width, picture.height), (98, 50));
    assert_eq!(picture.planes[0].len(), 98 * 50);
    assert_eq!(picture.planes[1].len(), 98 * 25);
    assert!(picture.planes[0].iter().all(|luma| luma.abs_diff(128) < 4));
}

#[test]
fn damaged_and_oversized_video_is_refused() {
    let (_, data) = CardEncoder::default().encode(Card::draw(4, 4, 1), true);
    for codec in [Codec::H264, Codec::Vp8] {
        for cut in [1, 9, 30, 60, data.len() / 2] {
            let _ = Decoder::default().decode(&encoded(codec, data[..cut].to_vec()), false);
        }
    }
    let huge = Card {
        width: 3_088,
        height: 3_072,
        ..Card::draw(1, 1, 1)
    };
    let (_, huge) = CardEncoder::default().encode(huge, true);
    let refused = Decoder::default().decode(&encoded(Codec::H264, huge), false);
    assert!(matches!(refused, Err(Problem::TooLarge(3_088, 3_072))));
}
