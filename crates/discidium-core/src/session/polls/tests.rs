use discidium_replay::{FakeDiscord, Recording};

use super::super::tests::{WAIT, connected, wait_for};
use super::*;
use crate::AccountKind;

const GENERAL: ChannelId = ChannelId::new(2101);

fn poll() -> NewPoll {
    let emoji = |id: Option<u64>, name: &str| ReactionEmoji {
        id: id.map(discidium_model::Id::new),
        name: Some(name.to_owned()),
        animated: false,
    };
    NewPoll {
        question: "Tabs or spaces?".to_owned(),
        answers: vec![
            ("Tabs".to_owned(), Some(emoji(None, "🔥"))),
            ("Spaces".to_owned(), Some(emoji(Some(7002), "ferris"))),
            ("Both".to_owned(), None),
        ],
        hours: 72,
        several: true,
    }
}

#[tokio::test]
async fn a_poll_is_sent_and_can_be_ended_early() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::Bot).await;
    session.send_poll(GENERAL, &poll());
    let sent = |event: &ClientEvent| matches!(event, ClientEvent::PollSent { problem: None });
    wait_for(&mut events, sent).await;
    let body = fake.requests().pop().unwrap().body.unwrap();
    assert_eq!(
        body["poll"],
        json!({
            "question": {"text": "Tabs or spaces?"},
            "answers": [
                {"poll_media": {"text": "Tabs", "emoji": {"name": "🔥"}}},
                {"poll_media": {"text": "Spaces", "emoji": {"id": "7002"}}},
                {"poll_media": {"text": "Both"}},
            ],
            "allow_multiselect": true, "duration": 72, "layout_type": 1,
        })
    );
    let newest = || {
        let messages = session.cache().messages(GENERAL).cloned().unwrap();
        messages.entries().last().unwrap().message.clone()
    };
    let message = newest();
    assert_eq!(message.poll.unwrap().answers.len(), 3);
    session.end_poll(GENERAL, message.id);
    let path = format!("/channels/2101/polls/{}/expire", message.id);
    let ended = |fake: &FakeDiscord| fake.requests().iter().any(|asked| asked.path == path);
    assert!(fake.wait_until(WAIT, ended).await);
    wait_for(&mut events, |_| newest().poll.unwrap().is_finalized()).await;
}

#[tokio::test]
async fn a_refused_poll_says_why() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let refusal = json!({"message": "Polls are off here", "code": 0});
    fake.respond("POST", "/channels/2101/messages", 403, refusal);
    session.send_poll(GENERAL, &poll());
    let event = wait_for(&mut events, |event| {
        matches!(event, ClientEvent::PollSent { .. })
    })
    .await;
    let ClientEvent::PollSent { problem } = event else {
        unreachable!()
    };
    assert!(problem.unwrap().contains("Polls are off here"));
}
