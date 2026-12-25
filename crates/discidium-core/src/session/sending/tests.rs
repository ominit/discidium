use discidium_replay::{FakeDiscord, Recording};

use super::super::tests::{connected, sent, wait_for, wait_sent};
use super::*;

const GENERAL: ChannelId = ChannelId::new(2101);
const MESSAGES: &str = "/channels/2101/messages";

fn with_file(content: &str, name: &str, bytes: &[u8]) -> Outgoing {
    Outgoing {
        files: vec![OutgoingFile {
            name: name.to_owned(),
            size: None,
            source: FileSource::memory(bytes.to_vec()),
        }],
        ..Outgoing::new(GENERAL, content.to_owned())
    }
}

async fn uploaded(kind: AccountKind) -> (FakeDiscord, Message) {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, kind).await;
    session.send(with_file("see attached", "notes.txt", b"hello file"));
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
    session.send(with_file("", "nothing.txt", b""));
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
async fn a_file_can_be_a_reply() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    let reply = ReplyTo {
        message: MessageId::new(3005),
        ping: false,
    };
    session.send(Outgoing {
        reply_to: Some(reply),
        ..with_file("", "notes.txt", b"hello")
    });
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
    session.send(with_file("with a file", "notes.txt", b"hello"));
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
    session.send(Outgoing {
        voice: Some(VoiceClip {
            seconds: 2.5,
            waveform: vec![0, 128, 255],
        }),
        ..with_file("", VOICE_FILE, b"OggS")
    });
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

fn refuse_once(fake: &FakeDiscord) {
    let refusal = json!({"message": "Missing Permissions", "code": 50013});
    fake.respond("POST", MESSAGES, 403, refusal);
    fake.respond(
        "POST",
        MESSAGES,
        200,
        json!({
            "id": "9999", "channel_id": "2101", "content": "look at this",
            "author": {"id": "1000", "username": "you"},
            "timestamp": "2026-12-01T00:00:00.000000+00:00",
        }),
    );
}

#[tokio::test]
async fn a_failed_upload_can_be_sent_again_as_it_was() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    refuse_once(&fake);
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let nonce = session.send(Outgoing {
        reply_to: Some(ReplyTo {
            message: MessageId::new(3005),
            ping: false,
        }),
        ..with_file("look", "notes.txt", b"hello")
    });
    assert!(session.cache().messages(GENERAL).is_none());
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::SendFailed { .. })
    })
    .await;
    let shown = session.cache().messages(GENERAL).cloned().unwrap();
    let shown = shown.get(nonce).unwrap();
    assert!(matches!(&shown.state, crate::MessageState::Failed(_)));
    assert_eq!(shown.message.attachments[0].filename, "notes.txt");

    session.resend(nonce).unwrap();
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::MessageSent { .. })
    })
    .await;
    let again = sent(&fake, "POST", MESSAGES).remove(1).body.unwrap();
    assert_eq!(again["content"], "look");
    assert_eq!(again["attachments"][0]["filename"], "notes.txt");
    assert_eq!(again["message_reference"]["message_id"], "3005");
    assert_eq!(again["allowed_mentions"]["replied_user"], false);
    assert_eq!(session.cache().unsent().count(), 0);
}

#[tokio::test]
async fn restored_messages_wait_to_be_sent_again() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let nonce = MessageId::from_timestamp_ms(now_ms());
    let unsent = Unsent {
        message: Outgoing::new(GENERAL, "earlier".to_owned()),
        error: Some("it was interrupted".to_owned()),
    };
    session.restore_unsent([(nonce, unsent)]);
    session.load_history(GENERAL);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::HistoryLoaded { .. })
    })
    .await;
    let shown = session.cache().messages(GENERAL).cloned().unwrap();
    assert!(matches!(
        &shown.get(nonce).unwrap().state,
        crate::MessageState::Failed(_)
    ));
    assert!(sent(&fake, "POST", MESSAGES).is_empty());
    session.discard_unsent(nonce);
    assert_eq!(session.cache().unsent().count(), 0);
}
