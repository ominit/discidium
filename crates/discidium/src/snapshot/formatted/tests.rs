use discidium_replay::Recording;
use rune::HourCycle;

use super::*;

#[test]
fn a_round_trip_reuses_the_rows_until_the_content_or_clock_changes() {
    let mut cache = crate::demo::cache(&Recording::demo());
    let channel = ChannelId::new(2102);
    let help = Focus::at(Place::Guild(GuildId::new(2000)), Some(channel));
    let other = Focus::at(Place::Home, Some(ChannelId::new(5000)));
    let today = Today::now(HourCycle::H24);
    let now = Instant::now();
    let mut formatted = Formatted::default();
    let mut shown = formatted.build(&cache, &help, now, &today, &mut Snapshot::default());
    let first = shown.channel.as_ref().unwrap().messages.as_ptr();
    shown = formatted.build(&cache, &other, now, &today, &mut shown);
    assert!(formatted.previous.is_some());
    shown = formatted.build(&cache, &help, now, &today, &mut shown);
    assert_eq!(shown.channel.as_ref().unwrap().messages.as_ptr(), first);
    let changed = Today::now(HourCycle::H12);
    shown = formatted.build(&cache, &help, now, &changed, &mut shown);
    assert_eq!(shown, build(&cache, &help, now, &changed));
    shown = formatted.build(&cache, &other, now, &changed, &mut shown);
    cache.remove_message(channel, MessageId::new(3202));
    shown = formatted.build(&cache, &help, now, &changed, &mut shown);
    assert_eq!(shown, build(&cache, &help, now, &changed));
    assert_eq!(shown.channel.unwrap().messages.len(), 2);
}
