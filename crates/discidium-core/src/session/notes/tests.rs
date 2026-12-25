use discidium_replay::{FakeDiscord, Recording};
use serde_json::json;

use super::super::tests::{WAIT, connected, wait_for};
use super::*;

const ADA: UserId = UserId::new(1001);
const PATH: &str = "/users/@me/notes/1001";

#[tokio::test]
async fn a_note_is_loaded_once_and_saved() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond(
        "GET",
        PATH,
        200,
        json!({"note": "met at a talk", "user_id": "1"}),
    );
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.load_note(ADA);
    session.load_note(ADA);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::NoteLoaded { .. })
    })
    .await;
    assert_eq!(session.cache().note(ADA), Some("met at a talk"));
    session.save_note(ADA, "met at a talk".to_owned());
    session.save_note(ADA, "likes tea".to_owned());
    let saves = |fake: &FakeDiscord| {
        let requests = fake.requests().into_iter();
        requests
            .filter(|request| request.path == PATH && request.method == "PUT")
            .map(|request| request.body.unwrap())
            .collect::<Vec<_>>()
    };
    assert!(fake.wait_until(WAIT, |fake| !saves(fake).is_empty()).await);
    assert_eq!(saves(&fake), [json!({"note": "likes tea"})]);
    let asked = fake.requests().into_iter();
    assert_eq!(
        asked
            .filter(|request| request.method == "GET" && request.path == PATH)
            .count(),
        1
    );
}

#[tokio::test]
async fn nobody_has_a_note_at_first_and_a_refused_one_is_taken_back() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond(
        "GET",
        PATH,
        404,
        json!({"message": "Unknown User", "code": 10013}),
    );
    fake.respond("PUT", PATH, 400, json!({"message": "too long", "code": 0}));
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.load_note(ADA);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::NoteLoaded { .. })
    })
    .await;
    assert_eq!(session.cache().note(ADA), Some(""));
    session.save_note(ADA, "x".repeat(300));
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::RequestFailed { .. })
    })
    .await;
    assert_eq!(session.cache().note(ADA), Some(""));
}

#[tokio::test]
async fn a_note_written_elsewhere_shows_up() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    fake.dispatch("USER_NOTE_UPDATE", json!({"id": "1001", "note": "hi"}));
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::Gateway(event) if event.name() == "USER_NOTE_UPDATE"),
    )
    .await;
    assert_eq!(session.cache().note(ADA), Some("hi"));
}
