use serde_json::json;

use super::super::tests::{event, message, ready, ready_cache, user};
use super::*;

const CHANNEL: ChannelId = ChannelId::new(111);
const LOCAL_ID: MessageId = MessageId::new(77);

fn sending(cache: &mut Cache) {
    let unsent = Unsent {
        message: Outgoing::new(CHANNEL, "hello".to_owned()),
        error: None,
    };
    cache.keep_unsent(LOCAL_ID, unsent);
}

fn state(cache: &Cache, id: MessageId) -> Option<&MessageState> {
    Some(&cache.messages(CHANNEL)?.get(id)?.state)
}

#[test]
fn replaces_a_pending_message_by_nonce() {
    let mut cache = ready_cache();
    sending(&mut cache);
    assert_eq!(state(&cache, LOCAL_ID), Some(&MessageState::Pending));
    let mut sent = message("90", "111", &user("1", "me"), "hello");
    sent["nonce"] = json!(LOCAL_ID.to_string());
    cache.apply(&event("MESSAGE_CREATE", &sent));
    assert_eq!(cache.messages(CHANNEL).unwrap().entries().len(), 1);
    assert_eq!(state(&cache, MessageId::new(90)), Some(&MessageState::Sent));
    assert_eq!(cache.unsent().count(), 0);
    cache.fail_unsent(LOCAL_ID, "too late".to_owned());
    assert_eq!(state(&cache, LOCAL_ID), None);
}

#[test]
fn a_failed_message_outlives_a_new_session_and_a_jump() {
    let mut cache = ready_cache();
    sending(&mut cache);
    cache.fail_unsent(LOCAL_ID, "blocked".to_owned());
    let failed = MessageState::Failed("blocked".to_owned());
    assert_eq!(state(&cache, LOCAL_ID), Some(&failed));
    cache.reset_messages(CHANNEL);
    assert_eq!(state(&cache, LOCAL_ID), Some(&failed));
    cache.apply(&ready());
    assert_eq!(state(&cache, LOCAL_ID), Some(&failed));
}

#[test]
fn a_deleted_channel_takes_its_unsent_messages_along() {
    let mut cache = ready_cache();
    sending(&mut cache);
    let channel = json!({"id": "111", "type": 0, "guild_id": "100"});
    cache.apply(&event("CHANNEL_DELETE", &channel));
    assert_eq!(cache.unsent().count(), 0);
}
