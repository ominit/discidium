use discidium_replay::{FakeDiscord, ReceivedRequest, Recording};

use super::super::tests::{WAIT, connected, wait_for};
use super::*;

const GENERAL: ChannelId = ChannelId::new(2101);

fn sent(fake: &FakeDiscord, method: &str, path: &str) -> Vec<ReceivedRequest> {
    fake.requests()
        .into_iter()
        .filter(|request| request.method == method && request.path == path)
        .collect()
}

async fn wait_sent(fake: &FakeDiscord, method: &str, path: &str) -> ReceivedRequest {
    assert!(
        fake.wait_until(WAIT, |fake| !sent(fake, method, path).is_empty())
            .await,
        "{method} {path} was never sent"
    );
    sent(fake, method, path).remove(0)
}

async fn uploaded(kind: AccountKind) -> (FakeDiscord, Message) {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, kind).await;
    let files = vec![Upload {
        name: "notes.txt".to_owned(),
        bytes: b"hello file".to_vec(),
    }];
    session.send_uploads(GENERAL, "see attached".to_owned(), files, None);
    let event = wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::Gateway(event) if event.name() == "MESSAGE_CREATE"),
    )
    .await;
    let ClientEvent::Gateway(event) = event else {
        unreachable!()
    };
    let discidium_model::gateway::Event::MessageCreate(message) = event.as_ref() else {
        unreachable!()
    };
    (fake, message.as_ref().clone())
}

#[tokio::test]
async fn users_store_files_before_sending_the_message() {
    let (fake, message) = uploaded(AccountKind::User).await;
    assert_eq!(message.content, "see attached");
    assert_eq!(message.attachments.len(), 1);
    let asked = sent(&fake, "POST", "/channels/2101/attachments").remove(0);
    assert_eq!(asked.body.unwrap()["files"][0]["file_size"], 10);
    let stored = fake
        .requests()
        .into_iter()
        .find(|request| request.method == "PUT" && request.path.starts_with("/stored/"))
        .unwrap();
    assert_eq!(stored.authorization, None);
    let posted = sent(&fake, "POST", "/channels/2101/messages").remove(0);
    let body = posted.body.unwrap();
    let name = body["attachments"][0]["uploaded_filename"]
        .as_str()
        .unwrap();
    assert_eq!(stored.path, format!("/stored/{name}"));
}

#[tokio::test]
async fn bots_send_files_with_the_message() {
    let (fake, message) = uploaded(AccountKind::Bot).await;
    assert_eq!(message.attachments.len(), 1);
    assert!(sent(&fake, "POST", "/channels/2101/attachments").is_empty());
}

#[tokio::test]
async fn an_empty_file_is_never_sent() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let files = vec![Upload {
        name: "nothing.txt".to_owned(),
        bytes: Vec::new(),
    }];
    session.send_uploads(GENERAL, String::new(), files, None);
    let event = wait_for(&mut events, |event| {
        matches!(event, ClientEvent::RequestFailed { .. })
    })
    .await;
    assert!(
        matches!(event, ClientEvent::RequestFailed { error, .. } if error.contains("nothing.txt"))
    );
    assert!(sent(&fake, "POST", "/channels/2101/messages").is_empty());
}

#[tokio::test]
async fn joining_a_server_looks_at_the_invite_first() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    session.join_invite("abc".to_owned());
    let joined = wait_sent(&fake, "POST", "/invites/abc").await;
    assert!(joined.body.unwrap()["session_id"].is_string());
    let looked = fake
        .requests()
        .iter()
        .position(|request| request.method == "GET" && request.path.starts_with("/invites/abc?"));
    assert!(looked.is_some());
}

#[tokio::test]
async fn an_ack_reuses_the_token_from_the_last_one() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    let arrive = async |id: &str| {
        fake.dispatch(
            "MESSAGE_CREATE",
            json!({
                "id": id, "channel_id": "2101", "content": "new", "timestamp": "t",
                "author": {"id": "1001", "username": "ada"},
            }),
        );
        let last: MessageId = id.parse().unwrap();
        tokio::time::timeout(WAIT, async {
            while session
                .cache()
                .channel(GENERAL)
                .and_then(|channel| channel.last_message_id)
                != Some(last)
            {
                sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        session.ack(GENERAL);
        wait_sent(&fake, "POST", &format!("/channels/2101/messages/{id}/ack")).await
    };
    fake.respond(
        "POST",
        "/channels/2101/messages/3900/ack",
        200,
        json!({"token": "chained"}),
    );
    let first = arrive("3900").await.body.unwrap();
    assert_eq!(first["token"], Value::Null);
    assert_eq!(first["flags"], 1);
    assert!(first["last_viewed"].as_u64().unwrap() > 4000);
    tokio::time::timeout(WAIT, async {
        while session.shared.ack_token.lock().unwrap().is_none() {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let second = arrive("3901").await.body.unwrap();
    assert_eq!(second["token"], "chained");
    assert_eq!(second.get("flags"), None);
}

#[tokio::test]
async fn typing_is_announced_after_a_moment_and_not_after_sending() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    let typing = "/channels/2101/typing";
    session.start_typing(GENERAL);
    session.send_message(GENERAL, "quick".to_owned(), None);
    wait_sent(&fake, "POST", "/channels/2101/messages").await;
    let other = ChannelId::new(2102);
    session.start_typing(other);
    session.start_typing(other);
    wait_sent(&fake, "POST", "/channels/2102/typing").await;
    assert_eq!(sent(&fake, "POST", "/channels/2102/typing").len(), 1);
    assert!(sent(&fake, "POST", typing).is_empty());
}

#[tokio::test]
async fn pins_load_and_change() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.load_pins(GENERAL);
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::PinsLoaded { channel } if *channel == GENERAL),
    )
    .await;
    assert!(
        session
            .cache()
            .pins(GENERAL)
            .is_some_and(|pins| !pins.is_empty())
    );
    let message = MessageId::new(3005);
    session.set_pinned(GENERAL, message, true);
    wait_sent(&fake, "PUT", "/channels/2101/messages/pins/3005").await;
    session.set_pinned(GENERAL, message, false);
    wait_sent(&fake, "DELETE", "/channels/2101/messages/pins/3005").await;
}

#[test]
fn days_count_from_the_first_discord_day() {
    assert_eq!(days_since_epoch(DISCORD_EPOCH_MS), 0);
    assert_eq!(days_since_epoch(DISCORD_EPOCH_MS + 1), 1);
    assert_eq!(days_since_epoch(DISCORD_EPOCH_MS + DAY_MS + 1), 2);
}

#[tokio::test]
async fn a_file_can_be_a_reply() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    let files = vec![Upload {
        name: "notes.txt".to_owned(),
        bytes: b"hello".to_vec(),
    }];
    let reply = ReplyTo {
        message: MessageId::new(3005),
        ping: false,
    };
    session.send_uploads(GENERAL, String::new(), files, Some(reply));
    let body = wait_sent(&fake, "POST", "/channels/2101/messages")
        .await
        .body
        .unwrap();
    assert_eq!(body["message_reference"]["message_id"], "3005");
    assert_eq!(body["allowed_mentions"]["replied_user"], false);
}

#[tokio::test]
async fn a_recorded_session_keeps_secrets_out() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.jsonl");
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let mut config = super::super::tests::config(&fake, AccountKind::User);
    config.account.token = "my-secret-token".to_owned();
    config.properties.installation_id = Some("my-secret-installation".to_owned());
    config.tap = Some(Arc::new(discidium_replay::Recorder::create(&path).unwrap()));
    let session = Session::start(config).unwrap();
    let mut events = session.subscribe();
    wait_for(&mut events, |event| {
        matches!(
            event,
            ClientEvent::Connection(crate::ConnectionState::Connected)
        )
    })
    .await;
    let files = vec![Upload {
        name: "notes.txt".to_owned(),
        bytes: b"hello".to_vec(),
    }];
    session.send_uploads(GENERAL, "with a file".to_owned(), files, None);
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::Gateway(event) if event.name() == "MESSAGE_CREATE"),
    )
    .await;
    let recorded = std::fs::read_to_string(&path).unwrap();
    assert!(recorded.contains("with a file"));
    assert!(recorded.contains("upload_filename"));
    assert!(!recorded.contains("my-secret"), "{recorded}");
    assert!(!recorded.contains("/api/stored/"), "{recorded}");
}

async fn voice_message(kind: AccountKind) -> (FakeDiscord, serde_json::Value) {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, kind).await;
    let message = VoiceMessage {
        ogg: b"OggS".to_vec(),
        seconds: 2.5,
        waveform: vec![0, 128, 255],
    };
    session.send_voice_message(GENERAL, message, None);
    let sent = wait_sent(&fake, "POST", "/channels/2101/messages").await;
    (fake, sent.body.unwrap())
}

#[tokio::test]
async fn a_voice_message_carries_its_length_and_waveform() {
    let (fake, body) = voice_message(AccountKind::User).await;
    assert_eq!(body["flags"], 8192);
    assert_eq!(body["content"], "");
    let attached = &body["attachments"][0];
    assert_eq!(attached["filename"], "voice-message.ogg");
    assert_eq!(attached["duration_secs"], 2.5);
    assert_eq!(attached["waveform"], "AID/");
    let asked = sent(&fake, "POST", "/channels/2101/attachments").remove(0);
    let file = &asked.body.unwrap()["files"][0];
    assert_eq!(file["original_content_type"], "audio/ogg");
}

#[tokio::test]
async fn bots_send_the_voice_message_with_its_file() {
    let (fake, body) = voice_message(AccountKind::Bot).await;
    assert_eq!(body["flags"], 8192);
    let attached = &body["attachments"][0];
    assert_eq!(attached["duration_secs"], 2.5);
    assert_eq!(attached["waveform"], "AID/");
    assert!(sent(&fake, "POST", "/channels/2101/attachments").is_empty());
}
