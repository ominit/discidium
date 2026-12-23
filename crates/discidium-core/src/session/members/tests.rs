use discidium_replay::{FakeDiscord, Recording};

use super::super::tests::{WAIT, connected};
use super::*;

#[test]
fn asks_for_the_blocks_around_what_is_on_screen() {
    assert_eq!(ranges(&(0..15)), [[0, 99]]);
    assert_eq!(ranges(&(80..95)), [[0, 99], [100, 199]]);
    assert_eq!(ranges(&(140..155)), [[0, 99], [100, 199]]);
    assert_eq!(ranges(&(495..510)), [[0, 99], [400, 499], [500, 599]]);
}

#[tokio::test]
async fn fast_scrolling_only_sends_where_it_stops() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    let (guild, channel) = (GuildId::new(2000), ChannelId::new(2101));
    session.subscribe_members(guild, channel);
    for start in (0..=5000).step_by(50) {
        session.show_members(guild, channel, &(start..start + 15));
    }
    session.show_members(guild, ChannelId::new(2102), &(900..915));
    let asked = |fake: &FakeDiscord| -> Vec<Value> {
        fake.sent()
            .into_iter()
            .filter(|payload| payload["op"] == 37)
            .map(|payload| payload["d"]["subscriptions"]["2000"].clone())
            .collect()
    };
    assert!(
        fake.wait_until(WAIT, |fake| asked(fake).len() == 2).await,
        "{:?}",
        asked(&fake)
    );
    assert_eq!(
        asked(&fake),
        [
            json!({
                "typing": true, "activities": true, "threads": true,
                "channels": {"2101": [[0, 99]]},
            }),
            json!({"channels": {"2101": [[0, 99], [4900, 4999], [5000, 5099]]}}),
        ]
    );
}
