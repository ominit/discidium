use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use discidium_core::model::gateway::Identify;
use serde_json::{Value, json};

use super::*;

struct Desk {
    plugin: DndIdle,
    asked: Arc<Mutex<Vec<Ask>>>,
    start: Instant,
}

impl Desk {
    fn new(settings: Value) -> Self {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let desk = Self {
            plugin: DndIdle::default(),
            asked: Arc::clone(&asked),
            start: Instant::now(),
        };
        let host = Host::new(move |ask| asked.lock().unwrap().push(ask));
        desk.plugin.start(host, &desk.values(settings));
        desk
    }

    fn values(&self, settings: Value) -> Values {
        let saved: BTreeMap<String, Value> = serde_json::from_value(settings).unwrap();
        self.plugin.about().values(&saved)
    }

    fn at(&self, now: u64, last_input: u64) -> Option<PresenceUpdate> {
        self.plugin.tick(&Moment {
            now: self.start + Duration::from_secs(now),
            last_input: self.start + Duration::from_secs(last_input),
            unix_ms: 1_000_000 + now * 1000,
        });
        let asked = self.asked.lock().unwrap().pop()?;
        assert_eq!(asked, Ask::SendPresence);
        Some(self.sent_as())
    }

    fn sent_as(&self) -> PresenceUpdate {
        let mut outbound = Outbound::Gateway(Command::PresenceUpdate(PresenceUpdate {
            since: None,
            activities: Vec::new(),
            status: Status::Online,
            afk: false,
        }));
        self.plugin.outbound(&mut outbound);
        let Outbound::Gateway(Command::PresenceUpdate(presence)) = outbound else {
            panic!("changed kind");
        };
        presence
    }
}

#[test]
fn starts_in_dnd_and_goes_idle_after_the_timeout() {
    let desk = Desk::new(json!({}));
    let first = desk.at(0, 0).unwrap();
    assert_eq!((first.status, first.afk), (Status::Dnd, false));
    assert_eq!(desk.at(60, 0), None);
    let idle = desk.at(600, 0).unwrap();
    assert_eq!((idle.status, idle.afk), (Status::Idle, true));
    assert_eq!(idle.since, Some(1_000_000));
    assert_eq!(desk.at(700, 0), None);
}

#[test]
fn activity_returns_to_dnd() {
    let desk = Desk::new(json!({}));
    desk.at(0, 0);
    desk.at(600, 0);
    let active = desk.at(650, 650).unwrap();
    assert_eq!((active.status, active.since), (Status::Dnd, None));
}

#[test]
fn can_stay_silent_on_the_phone_while_idle() {
    let desk = Desk::new(json!({"phone": false}));
    desk.at(0, 0);
    let idle = desk.at(600, 0).unwrap();
    assert_eq!((idle.status, idle.afk), (Status::Idle, false));
}

#[test]
fn hands_the_status_back_when_stopped() {
    let desk = Desk::new(json!({}));
    desk.plugin.stop();
    assert_eq!(*desk.asked.lock().unwrap(), [Ask::RestoreStatus]);
    desk.asked.lock().unwrap().clear();
    assert_eq!(desk.at(9_999, 0), None);
    assert_eq!(desk.sent_as().status, Status::Online);
}

#[test]
fn identifies_in_dnd() {
    let desk = Desk::new(json!({}));
    let mut identify = Outbound::Gateway(Command::Identify(Box::new(Identify {
        token: "t".to_owned(),
        properties: Value::Null,
        capabilities: None,
        intents: None,
        presence: None,
        compress: false,
        large_threshold: None,
        client_state: None,
        qos_token: None,
    })));
    desk.plugin.outbound(&mut identify);
    let Outbound::Gateway(Command::Identify(identify)) = identify else {
        panic!("changed kind");
    };
    assert_eq!(
        identify.presence.map(|presence| presence.status),
        Some(Status::Dnd)
    );
}

#[test]
fn new_settings_and_new_connections_send_the_presence_again() {
    let desk = Desk::new(json!({}));
    assert!(desk.at(0, 0).is_some());
    assert!(desk.at(0, 0).is_none());
    desk.plugin.configure(&desk.values(json!({"after": "30"})));
    assert!(desk.at(0, 0).is_some());
    assert!(desk.at(600, 0).is_none());
    desk.plugin
        .event(&ClientEvent::Connection(ConnectionState::Connected));
    assert!(desk.at(600, 0).is_some());
}
