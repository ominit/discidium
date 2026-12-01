use jiff::ToSpan;

use super::*;

#[test]
fn makes_initials() {
    assert_eq!(initials("Rust Corner"), "RC");
    assert_eq!(initials("lobby"), "L");
    assert_eq!(initials("  "), "?");
}

#[test]
fn renders_mentions_channels_and_emoji() {
    let rendered = render_content(
        "hi <@1> and <@!2>, see <#3> <:wave:4> <a:dance:5> <@&6> <not a tag> 1 < 2",
        |id| (id.get() == 1).then(|| "ada".to_owned()),
        |id| (id.get() == 3).then(|| "general".to_owned()),
    );
    assert_eq!(
        rendered,
        "hi @ada and @unknown-user, see #general :wave: :dance: @role <not a tag> 1 < 2"
    );
}

#[test]
fn labels_times_relative_to_today() {
    let now = ZonedDateTime::now();
    let ms = |at: &ZonedDateTime| u64::try_from(at.timestamp().as_millisecond()).unwrap();
    let yesterday = now.checked_sub(1.day()).unwrap();
    let month_ago = now.checked_sub(30.days()).unwrap();
    assert!(time_label(ms(&now), &now).starts_with("Today at "));
    assert!(time_label(ms(&yesterday), &now).starts_with("Yesterday at "));
    assert_eq!(
        time_label(ms(&month_ago), &now),
        month_ago.strftime("%Y-%m-%d %H:%M").to_string()
    );
}

#[test]
fn parses_discord_timestamps() {
    assert_eq!(
        parse_timestamp_ms("2026-11-30T18:04:00.000000+00:00"),
        Some(1_796_061_840_000)
    );
    assert_eq!(parse_timestamp_ms(""), None);
}

#[test]
fn message_bodies_keep_custom_emoji_for_the_renderer() {
    let rendered = render_mentions("<@1> <:wave:4>", |_| Some("ada".to_owned()), |_| None);
    assert_eq!(rendered, "@ada <:wave:4>");
}
