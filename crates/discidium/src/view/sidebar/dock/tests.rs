use super::name_fits;
use crate::view::{rail, sidebar};

#[test]
fn one_more_button_in_the_narrowest_sidebar_leaves_only_your_picture() {
    let narrowest = rail::WIDTH + sidebar::NARROWEST - 2.0 * super::MARGIN;
    assert!(name_fits(narrowest, 4));
    assert!(!name_fits(narrowest, 5));
    assert!(name_fits(narrowest + 34.0, 5));
}
