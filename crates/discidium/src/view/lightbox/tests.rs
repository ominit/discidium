use std::sync::Arc;

use super::*;
use crate::snapshot::Preview;

#[test]
fn offline_preview_stays_visible_until_the_full_image_decodes() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut images = Images::new(runtime.handle().clone(), Arc::new(|| {}), None, None);
    let lightbox = Lightbox {
        image: Preview {
            url: "large".to_owned(),
            width: 960,
            height: 540,
            source: [1920, 1080],
        },
        preview: Some("small".to_owned()),
        original: Some("original".to_owned()),
        name: "Photo".to_owned(),
    };
    let shown = |images: &Images| picture(&lightbox, images).map(Image::id);
    images.set_online(false);
    assert_eq!(shown(&images), None);
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='16' height='9'/>";
    images.expect("small", 400.0);
    images.loaded("small".to_owned(), svg.to_vec());
    let preview = images.get("small").unwrap();
    preview.wait().unwrap();
    let small = preview.id();
    assert_eq!(shown(&images), Some(small));

    images.set_online(true);
    images.expect("large", lightbox.image.longest());
    images.loaded("large".to_owned(), b"broken".to_vec());
    assert!(images.get("large").unwrap().wait().is_err());
    assert_eq!(shown(&images), Some(small));
    images.loaded("large".to_owned(), svg.to_vec());
    let full = images.get("large").unwrap();
    full.wait().unwrap();
    assert_ne!(full.id(), small);
    assert_eq!(shown(&images), Some(full.id()));
}
