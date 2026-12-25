use super::*;
use crate::video::Codec;

const ADA: UserId = UserId::new(1);
const BIG: f64 = 1280.0 * 720.0;
const SMALL: f64 = 320.0 * 180.0;

fn layer(ssrc: u32, quality: u8) -> Layer {
    Layer {
        ssrc,
        rtx: ssrc + 1,
        quality,
        active: true,
    }
}

fn camera() -> Vec<Layer> {
    vec![layer(10, 100), layer(20, 50)]
}

fn sees(user: UserId, pixels: f64) -> BTreeMap<UserId, f64> {
    BTreeMap::from([(user, pixels)])
}

fn vp8(sequence: u64, first: u8) -> Packet {
    Packet {
        sequence,
        time: sequence,
        marker: true,
        codec: Codec::Vp8,
        turn: None,
        payload: [0x10, first].as_slice().into(),
    }
}

#[test]
fn asks_for_nothing_until_a_camera_is_on_screen() {
    let mut tracks = Tracks::default();
    tracks.update(ADA, camera());
    let wants = tracks.wants();
    assert_eq!(wants.quality, BTreeMap::from([(10, 0), (20, 0)]));
    assert!(wants.pixels.is_empty());
    assert!(tracks.keyframes_wanted(Instant::now()).is_empty());
    assert!(tracks.receive(Instant::now(), 10, vp8(1, 0)).is_empty());
}

#[test]
fn picks_the_layer_that_fits_the_tile() {
    let mut tracks = Tracks::default();
    tracks.show(sees(ADA, SMALL));
    tracks.update(ADA, camera());
    assert_eq!(tracks.wants().quality, BTreeMap::from([(10, 0), (20, 50)]));
    assert_eq!(tracks.wants().pixels, BTreeMap::from([(20, SMALL)]));
    tracks.show(sees(ADA, BIG));
    assert_eq!(tracks.wants().quality, BTreeMap::from([(10, 100), (20, 0)]));
    tracks.update(ADA, vec![layer(20, 50)]);
    assert_eq!(tracks.wants().quality, BTreeMap::from([(20, 100)]));
}

#[test]
fn keeps_showing_the_old_layer_until_the_new_one_has_a_keyframe() {
    let now = Instant::now();
    let mut tracks = Tracks::default();
    tracks.show(sees(ADA, SMALL));
    tracks.update(ADA, camera());
    assert_eq!(tracks.receive(now, 20, vp8(1, 0)).len(), 1);
    tracks.show(sees(ADA, BIG));
    assert_eq!(tracks.keyframes_wanted(now), [10]);
    assert_eq!(tracks.receive(now, 20, vp8(2, 1)).len(), 1);
    assert!(tracks.receive(now, 10, vp8(7, 1)).is_empty());
    assert_eq!(tracks.receive(now, 10, vp8(8, 0)).len(), 1);
    assert!(tracks.receive(now, 20, vp8(3, 1)).is_empty());
}

#[test]
fn a_paused_or_stopped_camera_is_let_go() {
    let mut tracks = Tracks::default();
    tracks.show(sees(ADA, BIG));
    assert_eq!(tracks.camera(ADA), Camera::Off);
    tracks.update(ADA, camera());
    assert_eq!(tracks.camera(ADA), Camera::On);
    let paused = camera().into_iter().map(|layer| Layer {
        active: false,
        ..layer
    });
    assert!(tracks.update(ADA, paused.collect()).is_empty());
    assert_eq!(tracks.camera(ADA), Camera::Paused);
    assert!(tracks.keyframes_wanted(Instant::now()).is_empty());
    assert_eq!(tracks.due(), None);
    assert_eq!(tracks.update(ADA, Vec::new()).len(), 2);
    assert_eq!(tracks.camera(ADA), Camera::Off);
}

#[test]
fn a_damaged_picture_restarts_at_the_next_keyframe() {
    let now = Instant::now();
    let mut tracks = Tracks::default();
    tracks.show(sees(ADA, BIG));
    tracks.update(ADA, vec![layer(10, 100)]);
    assert_eq!(tracks.receive(now, 10, vp8(1, 0)).len(), 1);
    assert!(tracks.keyframes_wanted(now).is_empty());
    tracks.restart(ADA);
    assert_eq!(tracks.keyframes_wanted(now), [10]);
    assert!(tracks.receive(now, 10, vp8(2, 1)).is_empty());
    assert_eq!(tracks.receive(now, 10, vp8(3, 0)).len(), 1);
}

#[test]
fn small_changes_in_size_are_not_worth_mentioning() {
    let mut tracks = Tracks::default();
    tracks.update(ADA, camera());
    tracks.show(sees(ADA, BIG));
    let before = tracks.wants();
    for step in 1..20 {
        tracks.show(sees(ADA, BIG + f64::from(step) * 1_000.0));
        assert_eq!(tracks.wants(), before);
    }
    tracks.show(sees(ADA, BIG * 2.0));
    assert_ne!(tracks.wants(), before);
}
