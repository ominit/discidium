use super::*;

fn picture(parts: &[([u8; 4], usize)]) -> Vec<u8> {
    parts
        .iter()
        .flat_map(|(pixel, count)| std::iter::repeat_n(*pixel, *count).flatten())
        .collect()
}

#[test]
fn a_tile_takes_the_color_there_is_most_of() {
    let blue = [20, 40, 200, 255];
    let rgba = picture(&[
        ([250, 250, 250, 255], 300),
        (blue, 700),
        ([255, 0, 0, 0], 5000),
    ]);
    let found = dominant(&rgba).unwrap();
    assert_eq!(found, Color::srgb_u8(20, 40, 200));
}

#[test]
fn a_picture_with_nothing_in_it_has_no_color() {
    assert_eq!(dominant(&[]), None);
    assert_eq!(dominant(&picture(&[([255, 255, 255, 0], 64)])), None);
}

#[test]
fn tile_colors_are_dark_enough_for_white_text_and_keep_their_hue() {
    for color in [
        Color::WHITE,
        Color::BLACK,
        Color::srgb_u8(226, 219, 208),
        Color::srgb_u8(20, 40, 200),
        Color::srgb_u8(255, 230, 0),
    ] {
        let dark = darkened(color);
        let [light, ..] = dark.to_oklab();
        assert!((0.2..0.36).contains(&light), "{}", dark.hex());
        assert!(dark.luminance() < 0.08, "{}", dark.hex());
    }
    let [_, _, blue, _] = darkened(Color::srgb_u8(20, 40, 200)).to_oklab();
    assert!(blue < -0.03);
}
