use discidium_replay::Recording;

use super::*;

fn known(name: &str) -> Option<Found> {
    match name {
        "wave" => Some(Found::Standard("👋")),
        "ferris" => Some(Found::Custom("<:ferris:7000>".to_owned())),
        _ => None,
    }
}

fn typed(text: &str) -> TextEdit {
    let mut edit = TextEdit::new(text);
    edit.set_caret(text.len());
    finish_typed(&mut edit, known);
    edit
}

#[test]
fn the_closing_colon_turns_a_name_into_its_emoji() {
    assert_eq!(typed("hi :wave:").text, "hi 👋");
    assert_eq!(typed(":nope:").text, ":nope:");
    assert_eq!(typed("`:wave:").text, "`:wave:");
    assert_eq!(typed("at 10:wave:").text, "at 10👋");
    let custom = typed(":ferris:");
    assert_eq!(
        crate::state::completion::expand_pills(&custom),
        "<:ferris:7000>"
    );
}

#[test]
fn names_are_replaced_when_a_message_is_sent() {
    let sent = |text| replace_all(text, known);
    assert_eq!(sent(":wave::wave: :ferris:"), "👋👋 <:ferris:7000>");
    assert_eq!(sent("time: 10:30, :nope: :wave:"), "time: 10:30, :nope: 👋");
    for kept in [
        "`:wave:`",
        "```\n:wave:\n```",
        "https://example.com/:wave:",
        "<:wave:4>",
    ] {
        assert_eq!(sent(kept), kept);
    }
}

#[test]
fn a_servers_emoji_only_work_where_they_can_be_used() {
    let cache = crate::demo::cache(&Recording::demo());
    let here = Some(GuildId::new(2000));
    assert!(matches!(
        find(&cache, here, "ferris"),
        Some(Found::Custom(_))
    ));
    assert_eq!(find(&cache, None, "ferris"), None);
    assert_eq!(find(&cache, here, "party_parrot"), None, "animated");
    assert_eq!(find(&cache, None, "FIRE"), Some(Found::Standard("🔥")));
}
