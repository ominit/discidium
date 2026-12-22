use discidium_core::model::gateway::Identify;

use super::*;

fn enabled(push_while_idle: bool) -> DndIdle {
    DndIdle::new(Settings {
        enabled: true,
        idle_after: Duration::from_secs(600),
        push_while_idle,
    })
}

#[test]
fn starts_in_dnd_and_goes_idle_after_the_timeout() {
    let plugin = enabled(true);
    let start = Instant::now();
    let first = plugin.tick(start, start, 1_000_000).unwrap();
    assert_eq!((first.status, first.afk), (Status::Dnd, false));
    assert_eq!(
        plugin.tick(start + Duration::from_secs(60), start, 1_060_000),
        None
    );

    let idle = plugin
        .tick(start + Duration::from_secs(600), start, 1_600_000)
        .unwrap();
    assert_eq!((idle.status, idle.afk), (Status::Idle, true));
    assert_eq!(idle.since, Some(1_000_000));
    assert_eq!(
        plugin.tick(start + Duration::from_secs(700), start, 1_700_000),
        None
    );
}

#[test]
fn activity_returns_to_dnd() {
    let plugin = enabled(true);
    let start = Instant::now();
    plugin.tick(start, start, 0);
    plugin.tick(start + Duration::from_secs(600), start, 600_000);
    let back = start + Duration::from_secs(650);
    let active = plugin.tick(back, back, 650_000).unwrap();
    assert_eq!((active.status, active.since), (Status::Dnd, None));
}

#[test]
fn can_stay_silent_on_the_phone_while_idle() {
    let plugin = enabled(false);
    let start = Instant::now();
    plugin.tick(start, start, 0);
    let idle = plugin
        .tick(start + Duration::from_secs(600), start, 600_000)
        .unwrap();
    assert_eq!((idle.status, idle.afk), (Status::Idle, false));
}

#[test]
fn does_nothing_while_disabled() {
    let plugin = DndIdle::new(Settings::default());
    let start = Instant::now();
    assert_eq!(
        plugin.tick(start + Duration::from_secs(9_999), start, 0),
        None
    );
    assert!(!plugin.suppresses_notifications());
    let mut outbound = Outbound::Gateway(Command::PresenceUpdate(PresenceUpdate {
        since: None,
        activities: Vec::new(),
        status: Status::Online,
        afk: false,
    }));
    plugin.outbound(&mut outbound);
    let Outbound::Gateway(Command::PresenceUpdate(presence)) = outbound else {
        panic!("changed kind");
    };
    assert_eq!(presence.status, Status::Online);
}

#[test]
fn identifies_in_dnd_and_owns_presence_updates() {
    let plugin = enabled(true);
    let mut identify = Outbound::Gateway(Command::Identify(Box::new(Identify {
        token: "t".to_owned(),
        properties: serde_json::Value::Null,
        capabilities: None,
        intents: None,
        presence: None,
        compress: false,
        large_threshold: None,
        client_state: None,
        qos_token: None,
    })));
    plugin.outbound(&mut identify);
    let Outbound::Gateway(Command::Identify(identify)) = identify else {
        panic!("changed kind");
    };
    assert_eq!(
        identify.presence.map(|presence| presence.status),
        Some(Status::Dnd)
    );
}

#[test]
fn settings_changes_resend_the_presence() {
    let plugin = enabled(true);
    let start = Instant::now();
    assert!(plugin.tick(start, start, 0).is_some());
    assert!(plugin.tick(start, start, 0).is_none());
    plugin.update_settings(|settings| settings.push_while_idle = false);
    assert!(plugin.tick(start, start, 0).is_some());
}
