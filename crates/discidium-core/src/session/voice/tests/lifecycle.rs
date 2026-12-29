use discidium_voice::Camera;

use super::*;

const DM: ChannelId = ChannelId::new(5_000);

fn relay_id(session: &Session) -> task::Id {
    session.shared.with_call(|call| {
        let call = call.as_ref().unwrap();
        assert!(call.deadline.is_none());
        call.link.as_ref().unwrap().events.id()
    })
}

fn deadline(session: &Session) -> task::AbortHandle {
    session.shared.with_call(|call| {
        let call = call.as_ref().unwrap();
        call.deadline.as_ref().unwrap().0.abort_handle()
    })
}

fn lost() -> VoiceEvent {
    VoiceEvent::Lost {
        code: None,
        reason: "relay closed".to_owned(),
    }
}

async fn joined_dm(session: &Session, events: &mut UnboundedReceiver<ClientEvent>) {
    wait_for(events, |event| {
        assert!(!matches!(event, ClientEvent::CallEnded(_)));
        session
            .call()
            .is_some_and(|call| call.channel == DM && call.status == Status::Connected)
    })
    .await;
}

#[tokio::test]
async fn gateway_loss_stops_both_publications_even_while_voice_stays_connected() {
    for code in [4000, 4014] {
        let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
        let (session, mut events, _) = in_call(&fake).await;
        assert!(session.set_camera(true));
        assert!(session.set_broadcast(true));
        wait_for(&mut events, |_| {
            session
                .broadcast()
                .is_some_and(|s| s.stage == crate::StreamStage::Live)
        })
        .await;
        fake.disconnect(code);
        wait_for(&mut events, |event| {
            matches!(
                event,
                ClientEvent::Connection(
                    ConnectionState::Reconnecting { .. } | ConnectionState::Failed { .. }
                )
            )
        })
        .await;
        assert!(!session.camera_enabled());
        assert!(session.broadcast().is_none());
        if code == 4000 {
            wait_for(&mut events, |event| {
                matches!(event, ClientEvent::Connection(ConnectionState::Connected))
            })
            .await;
            assert_eq!(session.call().unwrap().status, Status::Connected);
            assert!(!session.camera_enabled());
            assert!(session.broadcast().is_none());
            assert_eq!(fake.sent().iter().filter(|msg| msg["op"] == 18).count(), 1);
        } else {
            assert!(!session.set_camera(true));
            assert!(!session.set_broadcast(true));
        }
    }
}

#[tokio::test]
async fn only_the_active_relay_can_change_or_end_the_call() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events, _) = in_call(&fake).await;
    let old = relay_id(&session);
    session.join_call(None, DM, false, false, Arc::new(Ears::default()));
    joined_dm(&session, &mut events).await;
    let current = relay_id(&session);
    let user = UserId::new(7_000);
    let before = session.call();
    for event in [
        VoiceEvent::Status(Status::Reconnecting),
        VoiceEvent::PrivacyCode(Some("stale".to_owned())),
        VoiceEvent::Camera {
            user,
            camera: Camera::On,
        },
        lost(),
    ] {
        session.shared.voice_event(old, event);
    }
    assert_eq!(session.call(), before);
    assert_eq!(session.camera(user), None);
    assert!(*session.shared.line.in_call.borrow());

    session.shared.voice_event(current, lost());
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::CallEnded(CallEnd::Failed))
    })
    .await;
    assert!(session.call().is_none());
    assert!(!*session.shared.line.in_call.borrow());
    assert!(
        fake.wait_until(WAIT, |fake| voice_states(fake).len() == 3)
            .await
    );
    assert_eq!(voice_states(&fake)[2]["channel_id"], Value::Null);
}

struct SwitchOnLeave(Mutex<Option<Session>>);

impl Middleware for SwitchOnLeave {
    fn name(&self) -> &str {
        "switch on leave"
    }

    fn outbound(&self, outbound: &mut Outbound) -> Decision {
        if let Outbound::Gateway(Command::Raw { op: VOICE_STATE, d }) = outbound
            && d["channel_id"].is_null()
        {
            let session = self.0.lock().unwrap().take().unwrap();
            session.join_call(None, DM, false, false, Arc::new(Ears::default()));
        }
        Decision::Continue
    }
}

#[tokio::test]
async fn a_leave_in_progress_cannot_disconnect_a_replacement() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events, _) = in_call(&fake).await;
    let switch = SwitchOnLeave(Mutex::new(Some(session.clone())));
    session
        .shared
        .middleware
        .set([Arc::new(switch) as Arc<dyn Middleware>]);
    session.shared.voice_event(relay_id(&session), lost());
    joined_dm(&session, &mut events).await;
    session.silence_call(true, false);
    assert!(
        fake.wait_until(WAIT, |fake| voice_states(fake).len() >= 3)
            .await
    );
    assert_eq!(voice_states(&fake)[2]["channel_id"], "5000");
}

#[tokio::test]
async fn a_missing_voice_server_times_out_and_leaves() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.hold_joins();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.join_call(Some(GUILD), LOUNGE, false, false, Arc::new(Ears::default()));
    wait_for(&mut events, |_| session.shared.call_session().is_some()).await;
    session.shared.with_call(|call| {
        let call = call.as_mut().unwrap();
        assert!(call.server.is_none());
        assert!(call.deadline.is_some());
        call.deadline = Some(JoinDeadline::new(&session.shared, Duration::ZERO));
    });
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::CallEnded(CallEnd::Failed))
    })
    .await;
    assert!(session.call().is_none());
    assert!(!*session.shared.line.in_call.borrow());
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::RequestFailed { error, .. } if error.contains("voice server"))
    })
    .await;
    assert!(
        fake.wait_until(WAIT, |fake| voice_states(fake).len() == 2)
            .await
    );
    assert_eq!(voice_states(&fake)[1]["channel_id"], Value::Null);
    fake.release_joins();
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Gateway(event) if matches!(event.as_ref(), Event::VoiceServerUpdate(_)))
    })
    .await;
    assert!(session.call().is_none());
}

#[tokio::test]
async fn a_server_answer_does_not_extend_the_wait_for_our_voice_state() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let voice = FakeVoice::start().await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.join_call(Some(GUILD), LOUNGE, false, false, Arc::new(Ears::default()));
    let waiting = deadline(&session);
    let server = VoiceServer {
        guild_id: Some(GUILD),
        channel_id: None,
        token: "voice".to_owned(),
        endpoint: Some(voice.url()),
    };
    voice_server(&session.shared, &server);
    connect(&session.shared);
    assert_eq!(deadline(&session).id(), waiting.id());
    session.shared.join_timed_out(waiting.id());
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::CallEnded(CallEnd::Failed))
    })
    .await;
    assert!(session.call().is_none());
}

#[tokio::test]
async fn replacing_or_completing_a_join_cancels_its_deadline() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.hold_joins();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.join_call(Some(GUILD), LOUNGE, false, false, Arc::new(Ears::default()));
    wait_for(&mut events, |_| session.shared.call_session().is_some()).await;
    let old = deadline(&session);
    session.join_call(None, DM, false, false, Arc::new(Ears::default()));
    let current = deadline(&session);
    session.shared.join_timed_out(old.id());
    wait_for(&mut events, |_| session.shared.call_session().is_some()).await;
    fake.release_joins();
    joined_dm(&session, &mut events).await;
    tokio::time::timeout(WAIT, async {
        while !old.is_finished() || !current.is_finished() {
            task::yield_now().await;
        }
    })
    .await
    .unwrap();
    session.shared.join_timed_out(current.id());
    assert_eq!(session.call().unwrap().status, Status::Connected);
}
