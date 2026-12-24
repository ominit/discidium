use super::*;

#[test]
fn faces_are_cut_to_a_circle() {
    let face = round(8, 8, vec![255; 8 * 8 * 4]);
    let alpha = |x: usize, y: usize| face[(y * 8 + x) * 4 + 3];
    assert_eq!((alpha(0, 0), alpha(7, 7)), (0, 0));
    assert_eq!((alpha(4, 4), alpha(4, 0)), (255, 255));
    assert_eq!(face[0], 255);
}
