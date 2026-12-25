use discidium_core::model::gateway::Event;
use discidium_replay::Recording;
use serde_json::value::to_raw_value;

use super::*;
use crate::demo;

fn labels(query: &str) -> Vec<(String, String)> {
    search(&demo::cache(&Recording::demo()), query, Scope::Everything)
        .into_iter()
        .map(|hit| (hit.label, hit.place))
        .collect()
}

#[test]
fn prefers_names_that_start_with_the_query() {
    let found = labels("gen");
    assert_eq!(
        found.first().unwrap(),
        &("general".to_owned(), "Rust Corner".to_owned())
    );
    let found = labels("a");
    assert_eq!(found.first().map(|(label, _)| label.as_str()), Some("Ada"));
    assert!(found.iter().any(|(label, _)| label == "announcements"));
    assert!(
        found.iter().any(|(label, _)| label == "Grace, linus"),
        "contains matches come after"
    );
}

#[test]
fn skips_categories() {
    assert_eq!(labels("lounge").len(), 1, "voice channels have text chat");
    assert!(labels("text channels").is_empty());
}

#[test]
fn steps_through_hits() {
    let mut switcher = Switcher::new(Scope::Everything, "");
    switcher.refresh(&demo::cache(&Recording::demo()));
    assert!(switcher.hits.len() > 2);
    switcher.step(true);
    switcher.step(true);
    switcher.step(false);
    assert_eq!(
        switcher.chosen(),
        switcher.hits.get(1).map(|hit| hit.target)
    );
}

fn with_member(cache: &mut Cache, id: &str, username: &str, nick: Option<&str>) {
    let member = serde_json::json!({
        "guild_id": "2000", "nick": nick, "roles": [],
        "user": {"id": id, "username": username, "global_name": "Someone"},
    });
    let event = Event::parse("GUILD_MEMBER_ADD", &to_raw_value(&member).unwrap()).unwrap();
    cache.apply(&event);
}

fn targets(cache: &Cache, query: &str, scope: Scope) -> Vec<Target> {
    search(cache, query, scope)
        .into_iter()
        .map(|hit| hit.target)
        .collect()
}

#[test]
fn finds_people_without_a_conversation() {
    let mut cache = demo::cache(&Recording::demo());
    with_member(&mut cache, "77", "generalist", Some("Helpful"));
    let person = Target::Person(UserId::new(77));
    for query in ["generalist", "@generalist", "@helpf", "someone"] {
        assert_eq!(
            targets(&cache, query, Scope::Everything),
            [person],
            "{query}"
        );
    }
    assert!(targets(&cache, "general", Scope::Everything).len() > 1);
    assert_eq!(targets(&cache, "@general", Scope::Everything), [person]);
    assert!(!targets(&cache, "generalist", Scope::ExistingConversations).contains(&person));
}

#[test]
fn people_you_already_talk_to_show_up_once() {
    let mut cache = demo::cache(&Recording::demo());
    with_member(&mut cache, "1001", "ada", None);
    let found = targets(&cache, "@ada", Scope::Everything);
    assert!(
        matches!(found.as_slice(), [Target::Channel(_)]),
        "{found:?}"
    );
}

#[test]
fn keeps_the_selection_when_more_people_arrive() {
    let mut cache = demo::cache(&Recording::demo());
    with_member(&mut cache, "77", "zed", None);
    let mut switcher = Switcher::new(Scope::Everything, "@z");
    switcher.refresh(&cache);
    with_member(&mut cache, "78", "za", None);
    assert!(switcher.refresh(&cache));
    assert_eq!(switcher.hits.len(), 2);
    assert_eq!(switcher.chosen(), Some(Target::Person(UserId::new(77))));
}

#[test]
fn an_at_sign_alone_lists_everyone_already_known() {
    let mut cache = Cache::default();
    for number in 0..20 {
        let id = (5000 + number).to_string();
        with_member(&mut cache, &id, &format!("someone{number:02}"), None);
    }
    let everyone = targets(&cache, "@", Scope::Everything);
    assert_eq!(everyone.len(), 20);
    assert_eq!(everyone.first(), Some(&Target::Person(UserId::new(5000))));
    assert!(targets(&cache, "", Scope::Everything).is_empty());
    assert!(targets(&cache, "@", Scope::ExistingConversations).is_empty());
}
