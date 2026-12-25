use super::*;

#[test]
fn pictures_are_named_by_their_contents() {
    assert_eq!(
        image_data(b"\x89PNG\r\n\x1a\n").as_deref(),
        Some("data:image/png;base64,iVBORw0KGgo=")
    );
    assert!(
        image_data(b"RIFF\0\0\0\0WEBP")
            .unwrap()
            .starts_with("data:image/webp;")
    );
    assert_eq!(image_data(b"RIFF\0\0\0\0WAVE"), None);
    assert_eq!(image_data(b"<svg/>"), None);
}
