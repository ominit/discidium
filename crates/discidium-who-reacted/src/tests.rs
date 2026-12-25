use std::collections::BTreeMap;
use std::sync::Arc;

use discidium_core::model::UserId;
use discidium_plugin::{Face, Reaction};
use serde_json::json;

use super::*;

fn started(show: &str) -> (WhoReacted, Arc<Mutex<Vec<Ask>>>) {
    let plugin = WhoReacted::default();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&asked);
    let saved = BTreeMap::from([(SHOW.to_owned(), json!(show))]);
    let values = plugin.about().values(&saved);
    plugin.start(Host::new(move |ask| log.lock().unwrap().push(ask)), &values);
    (plugin, asked)
}

fn people(count: u64) -> Vec<Face> {
    (1..=count)
        .map(|id| Face {
            id: UserId::new(id),
            name: format!("Person {id}"),
            initials: "P".to_owned(),
            avatar: None,
        })
        .collect()
}

#[test]
fn draws_as_many_faces_as_chosen_and_counts_the_rest() {
    let (plugin, _) = started("3");
    let people = people(5);
    let draw = |people| plugin.draw(&Slot::Reaction(&Reaction { count: 9, people }));
    let Some(Piece::Add(nodes)) = draw(&people) else {
        panic!("nothing drawn");
    };
    let [
        Node::People {
            people: shown,
            more,
        },
    ] = nodes.as_slice()
    else {
        panic!("drew {nodes:?}");
    };
    assert_eq!((shown.len(), *more), (3, 6));
    assert_eq!(draw(&[]), None);
}

#[test]
fn asks_only_for_what_is_on_screen_and_only_while_running() {
    let (plugin, asked) = started("5");
    let channel = ChannelId::new(1);
    plugin.on_screen(channel, &BTreeSet::new());
    assert!(asked.lock().unwrap().is_empty());
    let reacted = BTreeSet::from([MessageId::new(7)]);
    plugin.on_screen(channel, &reacted);
    let wanted = Ask::LoadReactors {
        channel,
        messages: vec![MessageId::new(7)],
    };
    assert_eq!(*asked.lock().unwrap(), [wanted]);
    plugin.stop();
    plugin.on_screen(channel, &reacted);
    assert_eq!(asked.lock().unwrap().len(), 1);
}
