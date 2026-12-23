use super::*;

#[test]
fn names_match_the_ones_discord_uses() {
    for (name, emoji) in [
        ("slight_smile", "🙂"),
        ("thumbsup", "👍"),
        ("+1", "👍"),
        ("heart", "❤️"),
        ("wave_tone1", "👋🏻"),
        ("flag_us", "🇺🇸"),
        ("regional_indicator_a", "🇦"),
        ("piñata", "🪅"),
        ("number_3", "3️⃣"),
    ] {
        assert_eq!(find(name), Some(emoji), "{name}");
    }
    assert_eq!(find("not_an_emoji"), None);
    assert_eq!(of("🙂").first(), Some(&"slight_smile"));
}

#[test]
fn every_emoji_in_the_picker_has_a_name() {
    let unnamed: Vec<&str> = crate::emoji::all_standard()
        .map(emojis::Emoji::as_str)
        .filter(|emoji| of(emoji).is_empty())
        .collect();
    assert_eq!(unnamed, [""; 0]);
}

#[test]
fn counts_messages_made_of_emoji() {
    assert_eq!(count_if_only("🔥"), Some(1));
    assert_eq!(count_if_only(" 👩‍👩‍👧 ❤️\n🇺🇸 "), Some(3));
    assert_eq!(count_if_only("🔥 hot"), None);
    assert_eq!(count_if_only("12"), None);
}
