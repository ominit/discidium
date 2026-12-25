use discidium_replay::{FakeDiscord, Recording};
use serde_json::json;

use super::*;
use crate::FileSource;
use crate::session::tests::{connected, wait_for};

const FORUM: ChannelId = ChannelId::new(2104);

fn draft() -> PostDraft {
    PostDraft {
        title: "Look at this".to_owned(),
        tags: vec![Id::new(7201)],
        content: "It works".to_owned(),
        files: vec![OutgoingFile {
            name: "shot.png".to_owned(),
            size: Some(3),
            source: FileSource::memory(vec![1, 2, 3]),
        }],
    }
}

async fn post(kind: AccountKind) -> (FakeDiscord, serde_json::Value) {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, kind).await;
    session.create_post(FORUM, draft());
    let opened = wait_for(&mut events, |event| {
        matches!(event, ClientEvent::ChannelOpened { .. })
    })
    .await;
    let ClientEvent::ChannelOpened { channel } = opened else {
        panic!("nothing opened");
    };
    assert!(session.cache().is_joined(channel));
    let sent = fake
        .requests()
        .into_iter()
        .find(|request| request.path == "/channels/2104/threads?use_nested_fields=true")
        .and_then(|request| request.body)
        .unwrap();
    (fake, sent)
}

#[tokio::test]
async fn people_upload_first_and_then_post() {
    let (fake, sent) = post(AccountKind::User).await;
    assert_eq!(sent["name"], "Look at this");
    assert_eq!(sent["applied_tags"], json!(["7201"]));
    assert_eq!(sent["message"]["content"], "It works");
    let file = &sent["message"]["attachments"][0];
    assert_eq!(file["filename"], "shot.png");
    let stored = format!("/stored/{}", file["uploaded_filename"].as_str().unwrap());
    assert!(fake.requests().iter().any(|request| request.path == stored));
}

#[tokio::test]
async fn bots_send_the_files_with_the_post() {
    let (fake, sent) = post(AccountKind::Bot).await;
    assert_eq!(
        sent["message"]["attachments"],
        json!([{ "id": 0, "filename": "shot.png" }])
    );
    let uploads = |path: &str| path.contains("/attachments");
    assert!(!fake.requests().iter().any(|request| uploads(&request.path)));
}

#[tokio::test]
async fn a_missing_file_stops_the_post() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let mut draft = draft();
    draft.files = vec![OutgoingFile {
        name: "gone.png".to_owned(),
        size: None,
        source: FileSource::Disk("does-not-exist.png".into()),
    }];
    session.create_post(FORUM, draft);
    let done = wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Server(ServerEvent::Finished { .. }))
    })
    .await;
    let ClientEvent::Server(ServerEvent::Finished { result, .. }) = done else {
        panic!("not finished");
    };
    assert!(result.unwrap_err().contains("could not read gone.png"));
}
