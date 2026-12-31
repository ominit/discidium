use discidium_replay::Recording;
use rune::HourCycle;
use serde_json::json;

use super::*;
use crate::demo;

fn today() -> Today {
    Today::now(HourCycle::H24)
}

fn message(value: serde_json::Value) -> Message {
    serde_json::from_value(value).unwrap()
}

#[test]
fn alerts_for_direct_messages() {
    let cache = demo::cache(&Recording::demo());
    let alert = alert_for(
        &cache,
        &message(json!({"id": "9000", "channel_id": "5000", "author": {"id": "1001", "username": "ada"}, "content": "ping <@1000>", "timestamp": ""})),
        &today(),
    )
    .unwrap();
    assert_eq!(
        alert,
        Notification::new("9000", "Ada")
            .body("ping @You")
            .group("1000:5000")
            .info("channel", "5000")
    );
}

#[test]
fn guild_messages_need_a_mention() {
    let cache = demo::cache(&Recording::demo());
    let plain = message(
        json!({"id": "9001", "channel_id": "2101", "author": {"id": "1001", "username": "ada"}, "content": "hi", "timestamp": ""}),
    );
    assert_eq!(alert_for(&cache, &plain, &today()), None);
    let mention = message(
        json!({"id": "9002", "channel_id": "2101", "author": {"id": "1001", "username": "ada"}, "content": "hi <@1000>", "timestamp": "", "mentions": [{"id": "1000", "username": "you"}]}),
    );
    assert_eq!(
        alert_for(&cache, &mention, &today()).unwrap(),
        Notification::new("9002", "Ada in #general · Rust Corner")
            .body("hi @You")
            .group("1000:2101")
            .info("channel", "2101")
    );
}

#[test]
fn never_alerts_for_your_own_messages() {
    let cache = demo::cache(&Recording::demo());
    let own = message(
        json!({"id": "9003", "channel_id": "5000", "author": {"id": "1000", "username": "you"}, "content": "hi", "timestamp": ""}),
    );
    assert_eq!(alert_for(&cache, &own, &today()), None);
}

#[test]
fn a_call_message_is_not_announced_twice() {
    let cache = demo::cache(&Recording::demo());
    let call = message(json!({
        "id": "9010", "channel_id": "5000", "type": 3, "content": "", "timestamp": "",
        "author": {"id": "1001", "username": "ada"},
    }));
    assert_eq!(alert_for(&cache, &call, &today()), None);
}

#[test]
fn only_a_body_click_opens_the_channel() {
    let mut click = Click {
        id: "call-1".into(),
        info: vec![
            ("channel".into(), "5000".into()),
            ("session".into(), "7".into()),
            ("rune.activation_token".into(), "focus".into()),
        ],
    };
    assert!(matches!(
        clicked(click.clone()),
        Some(Inbox::OpenChannel { session: 7, channel, activation })
            if channel.get() == 5000 && activation.as_deref() == Some("focus")
    ));
    click.info.push(("rune.action".into(), "unknown".into()));
    assert!(clicked(click).is_none());
}

#[test]
fn notification_clicks_require_the_original_instance_window_and_session() {
    let (first, primary) = channel();
    let (second, other) = channel();
    let wake: Wake = std::sync::Arc::new(|| {});
    let destinations = BTreeMap::from([(0, (first, wake.clone())), (1, (second, wake))]);
    let mut click = Click {
        id: "9000".into(),
        info: vec![("channel".into(), "5000".into())],
    };
    route(&destinations, click.clone());
    click.info.push(("instance".into(), INSTANCE.clone()));
    click.info.push(("window".into(), "1".into()));
    route(&destinations, click.clone());
    click.info.push(("session".into(), "7".into()));
    for (key, value) in [
        ("instance", "previous"),
        ("window", "invalid"),
        ("window", "2"),
        ("session", "invalid"),
    ] {
        let mut stale = click.clone();
        stale.info.iter_mut().find(|(k, _)| k == key).unwrap().1 = value.into();
        route(&destinations, stale);
    }
    assert!(primary.try_recv().is_err());
    assert!(other.try_recv().is_err());
    route(&destinations, click);
    assert!(matches!(
        other.try_recv(),
        Ok(Inbox::OpenChannel { session: 7, .. })
    ));
    assert!(primary.try_recv().is_err());
}

#[test]
fn a_ready_avatar_supplies_native_notification_pixels_without_changing_actions() {
    let cache = rune::image::ImageCache::new(std::sync::Arc::new(|| {}));
    let image = cache.load(br##"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="#ff0000"/></svg>"##.as_slice());
    image.wait().unwrap();
    let call = Notification::new("call", "Ada")
        .body("Incoming call")
        .action(ACCEPT, "Accept")
        .action(DECLINE, "Decline");
    assert_eq!(with_portrait(call.clone(), None), call);
    assert_eq!(
        with_portrait(call.clone(), Some(&image)),
        call.avatar(NotificationImage::rgba(2, 2, [255, 0, 0, 255].repeat(4)))
    );
}
