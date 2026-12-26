use discidium_replay::{FakeDiscord, Recording};

use super::super::tests::{WAIT, connected, wait_for};
use super::*;
use crate::AccountKind;

const GROUP: ChannelId = ChannelId::new(5100);

async fn group() -> (
    FakeDiscord,
    Session,
    tokio::sync::mpsc::UnboundedReceiver<ClientEvent>,
) {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    fake.dispatch(
        "CHANNEL_CREATE",
        json!({
            "id": "5100", "type": 3, "owner_id": "1000", "name": "Trip",
            "recipients": [{"id": "1001", "username": "ada"}, {"id": "1002", "username": "grace"}],
        }),
    );
    wait_for(&mut events, named("CHANNEL_CREATE")).await;
    (fake, session, events)
}

fn named(name: &'static str) -> impl FnMut(&ClientEvent) -> bool {
    move |event| matches!(event, ClientEvent::Gateway(event) if event.name() == name)
}

fn people(session: &Session) -> Vec<u64> {
    let group = session.cache().channel(GROUP).cloned().unwrap();
    session
        .cache()
        .recipients(&group)
        .into_iter()
        .map(|user| user.id.get())
        .collect()
}

#[tokio::test]
async fn people_come_and_go() {
    let (fake, session, mut events) = group().await;
    session.add_to_group(GROUP, vec![UserId::new(1003)]);
    wait_for(&mut events, named("CHANNEL_RECIPIENT_ADD")).await;
    assert_eq!(people(&session), [1001, 1002, 1003]);
    session.remove_from_group(GROUP, UserId::new(1001));
    wait_for(&mut events, named("CHANNEL_RECIPIENT_REMOVE")).await;
    assert_eq!(people(&session), [1002, 1003]);
    let asked = |method: &str, path: &str| {
        let requests = fake.requests();
        requests
            .iter()
            .any(|asked| asked.method == method && asked.path == path)
    };
    assert!(asked("PUT", "/channels/5100/recipients/1003"));
    assert!(asked("DELETE", "/channels/5100/recipients/1001"));
}

#[tokio::test]
async fn the_name_picture_and_owner_change() {
    let (fake, session, _events) = group().await;
    session.rename_group(GROUP, "Holiday");
    session.set_group_picture(GROUP, None);
    session.hand_over_group(GROUP, UserId::new(1002));
    let changes = |fake: &FakeDiscord| {
        let requests = fake.requests().into_iter();
        requests
            .filter(|request| request.method == "PATCH" && request.path == "/channels/5100")
            .map(|request| request.body.unwrap())
            .collect::<Vec<_>>()
    };
    assert!(fake.wait_until(WAIT, |fake| changes(fake).len() == 3).await);
    let sent = changes(&fake);
    for wanted in [
        json!({"name": "Holiday"}),
        json!({"icon": null}),
        json!({"owner": "1002"}),
    ] {
        assert!(sent.contains(&wanted), "{sent:?}");
    }
}

#[tokio::test]
async fn a_late_answer_does_not_undo_newer_changes() {
    let (fake, session, mut events) = group().await;
    fake.respond(
        "PATCH",
        "/channels/5100",
        200,
        json!({
            "id": "5100", "type": 3, "owner_id": "1000", "name": "Holiday",
            "recipients": [{"id": "1001", "username": "ada"}],
        }),
    );
    session.rename_group(GROUP, "Holiday");
    let asked = |fake: &FakeDiscord| {
        let requests = fake.requests();
        requests.iter().any(|request| request.method == "PATCH")
    };
    assert!(fake.wait_until(WAIT, asked).await);
    session.add_to_group(GROUP, vec![UserId::new(1003)]);
    wait_for(&mut events, named("CHANNEL_RECIPIENT_ADD")).await;
    assert_eq!(people(&session), [1001, 1002, 1003]);
}
