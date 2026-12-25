use super::*;

#[test]
fn faces_are_cut_to_a_circle() {
    let face = round(8, 8, vec![255; 8 * 8 * 4]);
    let alpha = |x: usize, y: usize| face[(y * 8 + x) * 4 + 3];
    assert_eq!((alpha(0, 0), alpha(7, 7)), (0, 0));
    assert_eq!((alpha(4, 4), alpha(4, 0)), (255, 255));
    assert_eq!(face[0], 255);
}

const TWO_FRAMES: &[u8] = b"\
    \x52\x49\x46\x46\x84\x00\x00\x00\x57\x45\x42\x50\x56\x50\x38\x58\x0a\x00\x00\x00\
    \x02\x00\x00\x00\x01\x00\x00\x01\x00\x00\x41\x4e\x49\x4d\x06\x00\x00\x00\xff\xff\
    \xff\xff\x00\x00\x41\x4e\x4d\x46\x28\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01\x00\
    \x00\x01\x00\x00\x64\x00\x00\x02\x56\x50\x38\x4c\x0f\x00\x00\x00\x2f\x01\x40\x00\
    \x00\x07\x10\xfd\x8f\xfe\x07\x22\xa2\xff\x01\x00\x41\x4e\x4d\x46\x28\x00\x00\x00\
    \x00\x00\x00\x00\x00\x00\x01\x00\x00\x01\x00\x00\x64\x00\x00\x00\x56\x50\x38\x4c\
    \x0f\x00\x00\x00\x2f\x01\x40\x00\x00\x07\x10\xd1\xff\xfe\x07\x22\xa2\xff\x01\x00\
";

#[test]
fn moving_pictures_move_whatever_their_address_ends_with() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (inbox, _received) = std::sync::mpsc::channel();
    let wake: Wake = Arc::new(|| {});
    let mut images = Images::new(runtime.handle().clone(), inbox, wake, None, None);
    for url in ["https://example.com/cat.webp?animated=true", "staged:1"] {
        images.loaded(url.to_owned(), TWO_FRAMES.to_vec());
        let image = images.get(url).unwrap();
        image.wait().unwrap();
        assert!(image.is_animated(), "{url}");
    }
}
