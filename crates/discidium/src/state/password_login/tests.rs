use super::*;

#[test]
fn phone_numbers_lose_their_spacing() {
    assert_eq!(login_name(" +1 (555) 010-0000 "), "+15550100000");
    assert_eq!(login_name(" ada+alt@example.com "), "ada+alt@example.com");
}
