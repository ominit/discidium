use super::*;

const GENERAL: ChannelId = ChannelId::new(2101);
const HISTORY: &str = "/channels/2101/messages?limit=50";

async fn gateway(events: &mut UnboundedReceiver<ClientEvent>, name: &str) -> Arc<Event> {
    let ClientEvent::Gateway(event) = wait_for(
        events,
        |event| matches!(event, ClientEvent::Gateway(event) if event.name() == name),
    )
    .await
    else {
        unreachable!()
    };
    event
}

async fn loaded(events: &mut UnboundedReceiver<ClientEvent>) {
    wait_for(
        events,
        |event| matches!(event, ClientEvent::HistoryLoaded { channel } if *channel == GENERAL),
    )
    .await;
}

#[tokio::test]
async fn partial_updates_and_deletes_win_over_a_delayed_history_page() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let release = fake.hold_response("GET", HISTORY);
    session.open_history(GENERAL);
    wait_sent(&fake, "GET", HISTORY).await;
    fake.dispatch(
        "MESSAGE_UPDATE",
        json!({
            "channel_id":"2101", "id":"3004", "content":"edited"
        }),
    );
    fake.dispatch(
        "MESSAGE_UPDATE",
        json!({
            "channel_id":"2101", "id":"3004", "pinned":true
        }),
    );
    fake.dispatch(
        "MESSAGE_UPDATE",
        json!({
            "channel_id":"2101", "id":"3005", "content":"removed"
        }),
    );
    fake.dispatch(
        "MESSAGE_DELETE_BULK",
        json!({
            "channel_id":"2101", "ids":["3001","3005"]
        }),
    );
    gateway(&mut events, "MESSAGE_DELETE_BULK").await;
    assert!(session.history_loading(GENERAL));
    release.send(()).unwrap();
    loaded(&mut events).await;

    let cache = session.cache();
    let history = cache.messages(GENERAL).unwrap();
    assert_eq!(history.entries().len(), 3);
    assert!(history.get(MessageId::new(3001)).is_none());
    assert!(history.get(MessageId::new(3005)).is_none());
    let message = &history.get(MessageId::new(3004)).unwrap().message;
    assert_eq!(message.content, "edited");
    assert!(message.pinned);
    drop(cache);
}

#[tokio::test]
async fn a_delayed_post_cannot_undo_an_edit_or_resurrect_a_deleted_message() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    for delete in [false, true] {
        let release = fake.hold_response("POST", "/channels/2101/messages");
        let nonce = session.send_message(GENERAL, "draft".to_owned(), None);
        let created = gateway(&mut events, "MESSAGE_CREATE").await;
        let Event::MessageCreate(message) = created.as_ref() else {
            unreachable!()
        };
        let id = message.id;
        let action = if delete {
            "MESSAGE_DELETE"
        } else {
            "MESSAGE_UPDATE"
        };
        fake.dispatch(
            action,
            json!({"channel_id":"2101", "id":id, "content":"edited"}),
        );
        gateway(&mut events, action).await;
        release.send(()).unwrap();
        wait_for(&mut events, |event| {
            matches!(event, ClientEvent::MessageSent { nonce: sent, id: confirmed, .. }
                if *sent == nonce && *confirmed == id)
        })
        .await;

        let cache = session.cache();
        assert!(cache.unsent().next().is_none());
        let row = cache.messages(GENERAL).unwrap().get(id);
        if delete {
            assert!(row.is_none());
        } else {
            assert_eq!(row.unwrap().message.content, "edited");
        }
        drop(cache);
    }
}

async fn reconnect(fake: &FakeDiscord, events: &mut UnboundedReceiver<ClientEvent>, code: u16) {
    fake.disconnect(code);
    wait_for(events, |event| {
        matches!(
            event,
            ClientEvent::Connection(ConnectionState::Reconnecting { .. })
        )
    })
    .await;
    gateway(events, if code == 4009 { "READY" } else { "RESUMED" }).await;
    wait_for(events, |event| {
        matches!(event, ClientEvent::Connection(ConnectionState::Connected))
    })
    .await;
}

#[tokio::test]
async fn repeated_resumes_advance_the_cursor_and_only_expiry_invalidates_history() {
    let demo = Recording::demo();
    let initial = demo.dispatches().count();
    let fake = FakeDiscord::start(&demo).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.open_history(GENERAL);
    loaded(&mut events).await;

    let message = json!({
        "channel_id":"2101","id":"3999","content":"original","timestamp":"",
        "author":{"id":"1001","username":"ada"}, "mentions":[{"id":"1000","username":"you"}]
    });
    let before = session.cache().mentions(GENERAL);
    fake.dispatch("MESSAGE_CREATE", message.clone());
    gateway(&mut events, "MESSAGE_CREATE").await;
    reconnect(&fake, &mut events, 4000).await;
    fake.dispatch(
        "MESSAGE_UPDATE",
        json!({
            "channel_id":"2101","id":"3999","content":"edited"
        }),
    );
    gateway(&mut events, "MESSAGE_UPDATE").await;
    reconnect(&fake, &mut events, 4000).await;
    let sent = fake.sent();
    let resumes: Vec<_> = sent.iter().filter(|p| p["op"] == 6).collect();
    assert_eq!(resumes.len(), 2);
    assert_eq!(resumes[0]["d"]["seq"], initial + 1);
    assert_eq!(resumes[1]["d"]["seq"], initial + 3);
    assert_eq!(resumes[1]["d"]["session_id"], "demo-session");
    fake.dispatch("MESSAGE_CREATE", message);
    gateway(&mut events, "MESSAGE_CREATE").await;
    {
        let cache = session.cache();
        assert_eq!(cache.mentions(GENERAL), before + 1);
        let history = cache.messages(GENERAL).unwrap();
        assert!(history.history_loaded);
        assert_eq!(history.entries().len(), 6);
        assert_eq!(
            history.get(MessageId::new(3999)).unwrap().message.content,
            "edited"
        );
        drop(cache);
    }

    reconnect(&fake, &mut events, 4009).await;
    assert_eq!(fake.sent().iter().filter(|p| p["op"] == 2).count(), 2);
    assert!(session.cache().history_stale(GENERAL));
    assert!(!session.ack_visible(GENERAL));
    session.open_history(GENERAL);
    loaded(&mut events).await;
    let cache = session.cache();
    let refreshed = cache.messages(GENERAL).unwrap();
    assert!(!refreshed.needs_refresh());
    assert_eq!(refreshed.entries().len(), 5);
    drop(cache);
}
