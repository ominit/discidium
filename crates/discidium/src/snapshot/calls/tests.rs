use discidium_core::model::gateway::Event;
use discidium_replay::Recording;
use rune::HourCycle;
use serde_json::{Value, json};

use super::*;
use crate::demo;

const DM: ChannelId = ChannelId::new(5_000);

fn cache() -> Cache {
    demo::cache(&Recording::demo())
}

fn apply(cache: &mut Cache, name: &str, data: &Value) {
    let raw = serde_json::value::RawValue::from_string(data.to_string()).unwrap();
    cache.apply(&Event::parse(name, &raw).unwrap());
}

fn call_message(participants: &[&str], ended: Option<&str>) -> Value {
    json!({
        "id": "9000", "channel_id": "5000", "type": 3, "content": "",
        "author": {"id": "1001", "username": "ada", "global_name": "Ada"},
        "timestamp": "2026-11-30T20:00:00.000000+00:00",
        "call": {"participants": participants, "ended_timestamp": ended},
    })
}

fn shown(cache: &Cache) -> (String, Option<CallAction>, Option<SystemKind>) {
    let view = build(
        cache,
        &Focus::at(Place::Home, Some(DM)),
        Instant::now(),
        &Today::now(HourCycle::H24),
    );
    let message = view.channel.unwrap().messages.pop().unwrap();
    (message.content, message.call, message.system)
}

#[test]
fn a_call_message_follows_the_call() {
    let mut cache = cache();
    apply(&mut cache, "MESSAGE_CREATE", &call_message(&["1001"], None));
    let ongoing = json!({
        "channel_id": "5000", "message_id": "9000", "ringing": ["1000"],
        "voice_states": [{"user_id": "1001", "channel_id": "5000", "session_id": "a"}],
    });
    apply(&mut cache, "CALL_CREATE", &ongoing);
    let started = "Ada started a call.".to_owned();
    assert_eq!(
        shown(&cache),
        (
            started.clone(),
            Some(CallAction::Join),
            Some(SystemKind::Call)
        )
    );
    let me = json!({"user_id": "1000", "channel_id": "5000", "session_id": "b"});
    apply(&mut cache, "VOICE_STATE_UPDATE", &me);
    assert_eq!(shown(&cache), (started, None, Some(SystemKind::Call)));

    apply(&mut cache, "CALL_DELETE", &json!({"channel_id": "5000"}));
    let end = Some("2026-11-30T21:10:00.000000+00:00");
    apply(
        &mut cache,
        "MESSAGE_UPDATE",
        &call_message(&["1001", "1000"], end),
    );
    assert_eq!(
        shown(&cache),
        (
            "Ada started a call that lasted an hour.".to_owned(),
            None,
            Some(SystemKind::Call)
        )
    );
}

#[test]
fn a_call_you_never_joined_was_missed() {
    let mut cache = cache();
    let end = Some("2026-11-30T20:00:20.000000+00:00");
    apply(&mut cache, "MESSAGE_CREATE", &call_message(&["1001"], end));
    assert_eq!(
        shown(&cache),
        (
            "You missed a call from Ada that lasted a few seconds.".to_owned(),
            Some(CallAction::CallBack),
            Some(SystemKind::MissedCall)
        )
    );
}

#[test]
fn shows_who_is_in_the_call_and_who_is_rung() {
    let mut cache = cache();
    let call = json!({
        "channel_id": "5100", "message_id": "9001", "ringing": ["1000", "1003"],
        "voice_states": [
            {"user_id": "1002", "channel_id": "5100", "session_id": "a", "self_mute": true},
        ],
    });
    apply(&mut cache, "CALL_CREATE", &call);
    let group = cache.channel(ChannelId::new(5_100)).unwrap();
    let view = call_view(&cache, group).unwrap();
    let names = |people: &[VoiceUser]| -> Vec<String> {
        people.iter().map(|person| person.name.clone()).collect()
    };
    assert_eq!(names(&view.people), ["Grace"]);
    assert!(view.people[0].muted);
    assert_eq!(names(&view.ringing), ["linus"]);
    assert!(view.away.is_empty() && view.ringing_me);
    assert_eq!(
        call_mark(&cache, group),
        Some(CallMark {
            people: 1,
            ringing_me: true
        })
    );
    assert_eq!(call_mark(&cache, cache.channel(DM).unwrap()), None);
}
