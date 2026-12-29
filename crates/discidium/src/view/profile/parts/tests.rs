use std::sync::Arc;

use discidium_core::model::UserId;
use discidium_replay::Recording;
use rune::HourCycle;

use super::*;
use crate::clock::Today;
use crate::demo;
use crate::snapshot::own_profile;

const PIXEL: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'/>";

fn images() -> (tokio::runtime::Runtime, Images) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (inbox, _received) = std::sync::mpsc::channel();
    let images = Images::new(runtime.handle().clone(), inbox, Arc::new(|| {}), None, None);
    (runtime, images)
}

#[test]
fn the_small_picture_stands_in_until_the_large_one_is_ready() {
    let cache = demo::cache(&Recording::demo());
    let mut profile = own_profile(&cache, &Today::now(HourCycle::H24)).unwrap();
    profile.id = UserId::new(1001);
    let (large, small) = ("https://example.com/256", "https://example.com/96");
    profile.picture = Some(large.to_owned());
    profile.small_picture = Some(small.to_owned());
    let (_runtime, mut images) = images();
    let shown = |images: &Images| best_picture(&profile, images).map(rune::image::Image::id);
    assert_eq!(shown(&images), None);
    images.expect(small, 48.0);
    images.loaded(small.to_owned(), PIXEL.to_vec());
    images.get(small).unwrap().wait().unwrap();
    let small = images.get(small).unwrap().id();
    assert_eq!(shown(&images), Some(small));
    images.expect(large, 120.0);
    images.loaded(large.to_owned(), PIXEL.to_vec());
    images.get(large).unwrap().wait().unwrap();
    let large = images.get(large).unwrap().id();
    assert_ne!(large, small);
    assert_eq!(shown(&images), Some(large));
}
