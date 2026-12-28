use jiff::ToSpan;

use super::*;

const NOW: i64 = 1_796_164_200;

fn at(hours: HourCycle) -> Today {
    Today::at("2026-12-01T22:30:00[+00:00]".parse().unwrap(), hours)
}

fn tag(inner: &str, hours: HourCycle) -> String {
    at(hours).tag(inner).unwrap().text
}

#[test]
fn labels_times_relative_to_today() {
    let now = ZonedDateTime::now();
    let ms = |at: &ZonedDateTime| u64::try_from(at.timestamp().as_millisecond()).unwrap();
    let yesterday = now.checked_sub(1.day()).unwrap();
    let month_ago = now.checked_sub(30.days()).unwrap();
    let today = Today::at(now.clone(), HourCycle::H24);
    assert_eq!(today.label(ms(&now)), now.strftime("%H:%M").to_string());
    assert!(today.label(ms(&yesterday)).starts_with("Yesterday at "));
    assert_eq!(
        today.label(ms(&month_ago)),
        month_ago.strftime("%Y-%m-%d %H:%M").to_string()
    );
}

#[test]
fn message_labels_and_tooltips_use_the_same_local_clock() {
    for hours in [HourCycle::H12, HourCycle::H24] {
        let today = at(hours);
        for days in [0, 1, 30] {
            let ms = today.now_ms() - days * 86_400_000;
            let moment = today.moment(ms);
            assert_eq!(moment.clock, today.clock(ms));
            assert_eq!(moment.label, today.label(ms));
            assert_eq!(moment.full, tag(&format!("{}:F", ms / 1000), hours));
        }
        let invalid = today.moment(u64::MAX);
        assert!(invalid.label.is_empty() && invalid.clock.is_empty() && invalid.full.is_empty());
    }
}

#[test]
fn an_end_on_another_day_names_the_day() {
    let today = at(HourCycle::H24);
    let after = |minutes: u64| today.now_ms() + minutes * 60_000;
    assert_eq!(today.until(after(15)), "Until 22:45");
    assert_eq!(today.until(after(3 * 24 * 60)), "Until Dec 4 at 22:30");
}

#[test]
fn twelve_hour_clocks_say_which_half_of_the_day() {
    let today = at(HourCycle::H12);
    let now = today.now_ms();
    assert_eq!(today.clock(now), "10:30 PM");
    assert_eq!(today.label(now), "10:30 PM");
    let midnight = now - (22 * 60 + 25) * 60_000;
    assert_eq!(today.clock(midnight), "12:05 AM");
    assert_eq!(today.until(now + 24 * 3_600_000), "Until Dec 2 at 10:30 PM");
}

#[test]
fn the_setting_wins_over_the_system() {
    assert_eq!(TimeFormat::System.hours(HourCycle::H12), HourCycle::H12);
    assert_eq!(
        TimeFormat::TwentyFourHours.hours(HourCycle::H12),
        HourCycle::H24
    );
    assert_eq!(
        TimeFormat::TwelveHours.hours(HourCycle::H24),
        HourCycle::H12
    );
}

#[test]
fn time_tags_follow_their_style() {
    let long = |hours| tag(&NOW.to_string(), hours);
    assert_eq!(long(HourCycle::H24), "December 1, 2026 22:30");
    assert_eq!(long(HourCycle::H12), "December 1, 2026 10:30 PM");
    for (style, shown) in [
        ("t", "22:30"),
        ("T", "22:30:00"),
        ("d", "2026-12-01"),
        ("D", "December 1, 2026"),
        ("f", "December 1, 2026 22:30"),
        ("F", "Tuesday, December 1, 2026 22:30"),
        ("s", "2026-12-01 22:30"),
        ("S", "2026-12-01 22:30:00"),
    ] {
        assert_eq!(tag(&format!("{NOW}:{style}"), HourCycle::H24), shown);
    }
    let today = at(HourCycle::H24);
    for wrong in ["", "soon", "1:x", "99999999999999999", "1:"] {
        assert!(today.tag(wrong).is_none(), "{wrong}");
    }
}

#[test]
fn an_age_is_never_in_the_future() {
    assert_eq!(age(0, 7_200_000), "2 hours ago");
    assert_eq!(age(5000, 0), "now");
}

#[test]
fn relative_tags_count_from_now() {
    for (seconds, shown) in [
        (0, "now"),
        (1, "in a second"),
        (-45, "45 seconds ago"),
        (60, "in a minute"),
        (-300, "5 minutes ago"),
        (3_600, "in an hour"),
        (-2 * 86_400, "2 days ago"),
        (40 * 86_400, "in a month"),
        (7_190, "in an hour"),
        (-800 * 86_400, "2 years ago"),
    ] {
        let found = at(HourCycle::H24)
            .tag(&format!("{}:R", NOW + seconds))
            .unwrap();
        assert_eq!(found.text, shown);
        assert!(
            found
                .full
                .ends_with(&at(HourCycle::H24).clock((NOW + seconds).unsigned_abs() * 1000))
        );
        assert_eq!(found.counts_from, Some(NOW + seconds));
    }
}
