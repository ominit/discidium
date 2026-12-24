use super::*;

#[test]
fn only_bots_still_have_a_number_after_their_name() {
    let handle = |number: &str| {
        let user = serde_json::json!({"id": "1", "username": "ada", "discriminator": number});
        serde_json::from_value::<User>(user).unwrap().handle()
    };
    assert_eq!(handle("0042"), "ada#0042");
    assert_eq!(handle("0"), "ada");
    assert_eq!(handle("0000"), "ada");
}
