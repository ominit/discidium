use super::*;

#[test]
fn bars_show_the_loudest_part_of_each_stretch() {
    assert_eq!(bars(&[1, 9, 2, 3], 2), [9, 3]);
    assert_eq!(bars(&[5, 7], 4), [5, 5, 7, 7]);
    assert_eq!(bars(&[], 2), [0, 0]);
}
