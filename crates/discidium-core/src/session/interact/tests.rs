use discidium_replay::{FakeDiscord, Recording};

use super::super::tests::{WAIT, connected};
use super::*;

const GENERAL: ChannelId = ChannelId::new(2101);
const POST: MessageId = MessageId::new(3900);

async fn with_message(message: Value) -> (FakeDiscord, Session) {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    fake.dispatch("MESSAGE_CREATE", message);
    tokio::time::timeout(WAIT, async {
        while session
            .cache()
            .messages(GENERAL)
            .and_then(|messages| messages.get(POST))
            .is_none()
        {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    (fake, session)
}

async fn body(fake: &FakeDiscord, path: &str, count: usize) -> Value {
    let found = |fake: &FakeDiscord| {
        fake.requests()
            .into_iter()
            .filter(|request| request.path == path)
            .collect::<Vec<_>>()
    };
    assert!(
        fake.wait_until(WAIT, |fake| found(fake).len() == count)
            .await
    );
    found(fake).pop().unwrap().body.unwrap()
}

#[tokio::test]
async fn voting_again_replaces_or_removes_the_vote() {
    let (fake, session) = with_message(json!({
        "id": "3900", "channel_id": "2101", "content": "", "timestamp": "t",
        "author": {"id": "1001", "username": "ada"},
        "poll": {
            "question": {"text": "Tabs?"},
            "answers": [
                {"answer_id": 1, "poll_media": {"text": "Yes"}},
                {"answer_id": 2, "poll_media": {"text": "No"}},
            ],
            "allow_multiselect": false,
        },
    }))
    .await;
    let path = "/channels/2101/polls/3900/answers/@me";
    let mine = async |answer: u32| {
        tokio::time::timeout(WAIT, async {
            while session
                .cache()
                .messages(GENERAL)
                .and_then(|messages| messages.get(POST))
                .and_then(|entry| entry.message.poll.as_ref())
                .is_none_or(|poll| poll.my_votes() != [answer])
            {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    };
    session.vote(GENERAL, POST, 1);
    assert_eq!(body(&fake, path, 1).await, json!({"answer_ids": [1]}));
    mine(1).await;
    session.vote(GENERAL, POST, 2);
    assert_eq!(body(&fake, path, 2).await, json!({"answer_ids": [2]}));
    mine(2).await;
    session.vote(GENERAL, POST, 2);
    assert_eq!(body(&fake, path, 3).await, json!({"answer_ids": []}));
}

#[tokio::test]
async fn a_button_press_names_the_app_and_the_button() {
    let (fake, session) = with_message(json!({
        "id": "3900", "channel_id": "2101", "content": "", "timestamp": "t", "flags": 32768,
        "author": {"id": "1004", "username": "helperbot", "bot": true},
        "components": [{"type": 1, "components": [
            {"type": 2, "style": 1, "label": "Go", "custom_id": "go"},
        ]}],
    }))
    .await;
    session.press_button(GENERAL, POST, "go");
    let sent = body(&fake, "/interactions", 1).await;
    assert_eq!(sent["type"], 3);
    assert_eq!(sent["application_id"], "1004");
    assert_eq!(sent["guild_id"], "2000");
    assert_eq!(sent["message_flags"], 32768);
    assert!(sent["session_id"].is_string());
    assert_eq!(
        sent["data"],
        json!({"component_type": 2, "custom_id": "go"})
    );
}

#[tokio::test]
async fn quick_votes_on_a_multiple_choice_poll_all_count() {
    let poll = |id: &str| {
        json!({
            "id": id, "channel_id": "2101", "content": "", "timestamp": "t",
            "author": {"id": "1001", "username": "ada"},
            "poll": {
                "question": {"text": "Toppings?"},
                "answers": [
                    {"answer_id": 1, "poll_media": {"text": "Olives"}},
                    {"answer_id": 2, "poll_media": {"text": "Basil"}},
                ],
                "allow_multiselect": true,
            },
        })
    };
    let (fake, session) = with_message(poll("3900")).await;
    session.vote(GENERAL, POST, 1);
    session.vote(GENERAL, POST, 2);
    let path = "/channels/2101/polls/3900/answers/@me";
    let mut sent = vec![body(&fake, path, 2).await];
    sent.extend(
        fake.requests()
            .into_iter()
            .filter(|request| request.path == path)
            .filter_map(|request| request.body),
    );
    assert!(sent.contains(&json!({"answer_ids": [1, 2]})), "{sent:?}");
}

#[tokio::test]
async fn a_refused_vote_is_taken_back() {
    let (fake, session) = with_message(json!({
        "id": "3900", "channel_id": "2101", "content": "", "timestamp": "t",
        "author": {"id": "1001", "username": "ada"},
        "poll": {
            "question": {"text": "Tabs?"},
            "answers": [{"answer_id": 1, "poll_media": {"text": "Yes"}}],
        },
    }))
    .await;
    fake.respond(
        "PUT",
        "/channels/2101/polls/3900/answers/@me",
        403,
        json!({"message": "Poll expired", "code": 520_001}),
    );
    let mut events = session.subscribe();
    session.vote(GENERAL, POST, 1);
    super::super::tests::wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::RequestFailed { action, .. } if action == "vote"),
    )
    .await;
    let poll = session.message(GENERAL, POST).unwrap().poll.unwrap();
    assert_eq!(poll.votes(1), (0, false));
}
