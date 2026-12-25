use super::*;

#[test]
fn every_emoji_in_a_message_is_counted_once() {
    let text = "hi 👍 <:pepe:1234567890> and <a:dance:9876543210> 👍 💯 3️⃣ 👏🏽 <@1234> 5";
    assert_eq!(
        in_text(text),
        [
            "thumbsup",
            "1234567890",
            "9876543210",
            "100",
            "three",
            "clap_tone3"
        ]
    );
}

#[test]
fn keys_name_standard_emoji_and_number_custom_ones() {
    let standard = ReactionEmoji {
        id: None,
        name: Some("❤".to_owned()),
        animated: false,
    };
    assert_eq!(of(&standard).as_deref(), Some("heart"));
    let custom = ReactionEmoji {
        id: Some(discidium_core::model::Id::new(42)),
        name: Some("ferris".to_owned()),
        animated: false,
    };
    assert_eq!(of(&custom).as_deref(), Some("42"));
}
