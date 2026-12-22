use std::sync::Arc;
use std::time::Duration;

use discidium_core::model::ChannelId;
use discidium_core::{Account, AccountKind, ClientEvent, ConnectionState, Session, SessionConfig};
use discidium_replay::{FakeDiscord, Recording};

use super::*;

async fn connected_session(fake: &FakeDiscord, plugin: Arc<SilentTyping>) -> Session {
    let mut config = SessionConfig::new(Account {
        kind: AccountKind::User,
        token: "token".to_owned(),
    });
    config.endpoints.api = fake.api_url();
    config.endpoints.gateway = fake.gateway_url();
    config.compress = false;
    config.middleware.push(plugin);
    let session = Session::start(config).unwrap();
    let mut events = session.subscribe();
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(event) = events.recv().await {
            if matches!(event, ClientEvent::Connection(ConnectionState::Connected)) {
                return;
            }
        }
    })
    .await
    .unwrap();
    session
}

fn typing_requests(fake: &FakeDiscord) -> usize {
    fake.requests()
        .iter()
        .filter(|request| request.path.ends_with("/typing"))
        .count()
}

#[tokio::test]
async fn typing_is_dropped_while_enabled() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let plugin = Arc::new(SilentTyping::new(true));
    let session = connected_session(&fake, Arc::clone(&plugin)).await;
    let channel = ChannelId::new(2101);

    session.start_typing(channel);
    session.load_history(channel);
    assert!(
        fake.wait_until(Duration::from_secs(5), |fake| fake
            .requests()
            .iter()
            .any(|request| request.path.contains("/messages")))
            .await
    );
    assert_eq!(typing_requests(&fake), 0);

    plugin.set_enabled(false);
    session.start_typing(channel);
    assert!(
        fake.wait_until(Duration::from_secs(5), |fake| typing_requests(fake) == 1)
            .await
    );
}
