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
        "hi <@1> and <@!2>, see <#3> <:wave:4> <a:dance:5> <@&6> <@&7> <not a tag> 1 < 2",
        &Names {
            user: &|id| (id.get() == 1).then(|| "ada".to_owned()),
            channel: &|id| (id.get() == 3).then(|| "general".to_owned()),
            role: &|id| (id.get() == 6).then(|| "mods".to_owned()),
            color: &|_| None,
            avatar: &|_| None,
        },
    );
    assert_eq!(
        rendered,
        "hi @ada and @unknown-user, see #general :wave: :dance: @mods @unknown-role <not a tag> 1 < 2"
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
fn describes_file_sizes() {
    assert_eq!(file_size(12), "12 bytes");
    assert_eq!(file_size(1536), "1.5 KB");
    assert_eq!(file_size(5 * 1024 * 1024), "5.0 MB");
    assert_eq!(
        file_size(3 * 1024 * 1024 * 1024 + 512 * 1024 * 1024),
        "3.5 GB"
    );
}

#[test]
fn reads_discord_message_links() {
    assert_eq!(
        message_link("https://discord.com/channels/1/2/3"),
        Some((ChannelId::new(2), Some(MessageId::new(3))))
    );
    assert_eq!(
        message_link("https://canary.discord.com/channels/@me/2"),
        Some((ChannelId::new(2), None))
    );
    assert_eq!(message_link("https://example.com/channels/1/2/3"), None);
    assert_eq!(message_link("https://discord.com/channels/1/x"), None);
}

#[test]
fn reads_invite_codes() {
    assert_eq!(
        invite_code("https://discord.gg/rust-lang").as_deref(),
        Some("rust-lang")
    );
    assert_eq!(
        invite_code("discord.com/invite/abc123?event=1").as_deref(),
        Some("abc123")
    );
    assert_eq!(invite_code("  xyz  ").as_deref(), Some("xyz"));
    assert_eq!(invite_code("not a code"), None);
    assert_eq!(invite_code(""), None);
}

#[test]
fn hides_all_but_the_end_of_contact_details() {
    assert_eq!(masked("ada@example.com"), "***@example.com");
    assert_eq!(masked("+15550100"), "*****0100");
    assert_eq!(masked("12"), "12");
}

#[test]
fn says_how_long_ago_something_started() {
    let minutes = |count: u64| elapsed(1000, 1000 + count * 60_000);
    assert_eq!(minutes(0), "less than a minute");
    assert_eq!(minutes(15), "15m");
    assert_eq!(minutes(125), "2h");
    assert_eq!(minutes(60 * 49), "2d");
    assert_eq!(elapsed(5000, 1000), "less than a minute");
    assert_eq!(ago(1000, 1000), "now");
    assert_eq!(ago(1000, 1000 + 3 * 60_000), "3m ago");
}

#[test]
fn says_how_long_something_lasted() {
    let minute = 60_000;
    for (ms, wanted) in [
        (0, "a few seconds"),
        (44_999, "a few seconds"),
        (45_000, "a minute"),
        (89_000, "a minute"),
        (90_000, "2 minutes"),
        (44 * minute, "44 minutes"),
        (45 * minute, "an hour"),
        (89 * minute, "an hour"),
        (90 * minute, "2 hours"),
        (600 * minute, "10 hours"),
    ] {
        assert_eq!(lasted(ms), wanted, "{ms}");
    }
}

#[test]
fn countdowns_grow_with_the_wait() {
    for (seconds, shown) in [(5, "0:05"), (90, "1:30"), (3_725, "1:02:05")] {
        assert_eq!(countdown(seconds), shown);
    }
}

#[test]
fn stopwatches_count_seconds() {
    assert_eq!(stopwatch(1000, 1000), "0:00");
    assert_eq!(stopwatch(1000, 66_000), "1:05");
    assert_eq!(stopwatch(0, 3_723_000), "1:02:03");
    assert_eq!(stopwatch(5000, 1000), "0:00");
}
