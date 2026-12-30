use super::*;

fn saved_account(token: &str) -> Parked {
    SavedAccount {
        account: Account {
            kind: AccountKind::User,
            token: token.to_owned(),
        },
        name: Some("other".to_owned()),
        picture: None,
    }
    .into()
}

fn two_saved_accounts(dir: &tempfile::TempDir) -> Harness {
    close(populated(dir));
    let mut recording = Recording::demo();
    for entry in &mut recording.entries {
        if let discidium_replay::Entry::GatewayReceived { payload } = entry
            && payload["t"] == "READY"
        {
            payload["d"]["user"] = json!({"id":"1009", "username":"other"});
        }
    }
    let mut other = Harness::build_in(recording, None, Some(dir.path().to_owned()));
    other.frames_until(connected);
    other.click("guild-2000");
    other.frames_until(|rt| rt.find("msg-3005").is_some());
    other.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({"id":"3981","channel_id":"2101","content":"second account only",
            "timestamp":"","author":{"id":"1001","username":"ada"}}),
    );
    other.frames_until(|rt| rt.find("msg-3981").is_some());
    close(other);

    let mut h = offline(dir, SAVED);
    h.rt.state
        .windows
        .parked_mut()
        .push(saved_account("MTAwOQ.saved"));
    h.frames_until(|rt| {
        rt.find("msg-3203").is_some() && rt.state.client().unwrap().keeping.seen.is_some()
    });
    h
}

#[test]
fn switching_offline_keeps_separate_histories_and_restores_the_previous_account_immediately() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = two_saved_accounts(&dir);
    h.click("channel-2101");
    assert!(h.rt.find("msg-3981").is_none());
    h.change(|s| {
        s.composer_field().insert("first draft");
        s.switch_account(0);
    });
    h.frames_until(|rt| {
        rt.find("msg-3981").is_some() && rt.state.client().unwrap().keeping.seen.is_some()
    });
    assert!(h.state().client().unwrap().composer.text.is_empty());
    h.state().stores.offline.as_ref().unwrap().finish();
    h.change(|s| {
        s.composer_field().insert("second draft");
        s.show_file_volume(Some((MessageId::new(3981), 0)));
        s.last_input = Some(Instant::now());
        s.switch_account(0);
        assert_eq!(s.client().unwrap().composer.text, "first draft");
        assert!(!s.is_attentive());
        assert!(s.listening.volume_open.is_none());
    });
    h.rt.frame(0.5);
    assert!(h.rt.find("msg-3005").is_some());
    assert!(h.rt.find("msg-3981").is_none());
    h.state().stores.offline.as_ref().unwrap().finish();
    for id in ["1000", "1009"] {
        assert!(
            dir.path()
                .join("cache")
                .join(id)
                .join("history.json")
                .exists()
        );
    }
    h.change(|s| {
        s.switch_account(0);
        assert_eq!(s.client().unwrap().composer.text, "second draft");
    });
    h.rt.frame(0.5);
    assert!(h.rt.find("msg-3981").is_some());
    h.change(|s| s.log_out_of(Some(0)));
    let fake = h.state().backend.replay.as_ref().unwrap();
    assert_eq!(fake.connections(), 0);
    assert!(fake.requests().is_empty());
    close(h);
    assert!(!dir.path().join("cache/1000/history.json").exists());
    assert!(dir.path().join("cache/1009/history.json").exists());
}

#[test]
fn a_second_switch_during_disk_load_keeps_the_intermediate_account() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = two_saved_accounts(&dir);
    h.change(|s| {
        s.switch_account(0);
        assert!(s.opening.is_some());
        s.switch_account(0);
    });
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.channel == Some(ChannelId::new(2102)))
    });
    assert_eq!(h.state().accounts().len(), 2);
    assert_eq!(h.state().accounts()[0].seed, 1009);
    h.change(|s| s.switch_account(0));
    h.frames_until(|rt| rt.find("msg-3981").is_some());
}

#[test]
fn switching_moves_the_checkmark_instead_of_the_account() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = two_saved_accounts(&dir);
    let names = |h: &Harness| {
        h.state()
            .accounts()
            .into_iter()
            .map(|account| account.name)
            .collect::<Vec<_>>()
    };
    h.click("status-picker");
    h.click("user-accounts");
    assert_eq!(names(&h), ["other", "You"]);
    assert!(h.place("account-0").1 < h.place("account-current").1);
    h.click("account-0");
    h.frames_until(|rt| rt.find("msg-3981").is_some());
    h.click("status-picker");
    h.click("user-accounts");
    assert_eq!(names(&h), ["other", "You"]);
    assert!(h.place("account-current").1 < h.place("account-0").1);
    h.click("account-0");
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    assert_eq!(names(&h), ["other", "You"]);
}

#[test]
fn popping_out_an_offline_account_uses_its_own_cache_while_waiting_for_properties() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = two_saved_accounts(&dir);
    let (_, app) = h.change(|state| state.account_window(0)).unwrap();
    let mut other = app
        .headless_runtime_with_on_ready(crate::placement::DEFAULT_SIZE, rune::Env::new(true, 1.0));
    h.frames_until(|_| {
        other.frame(1.0 / 60.0);
        other.find("msg-3981").is_some()
    });
    assert!(h.rt.find("msg-3981").is_none());
    assert!(other.state.client().unwrap().using_saved_account());
    let fake = h.state().backend.replay.as_ref().unwrap();
    assert_eq!(fake.connections(), 0);
    assert!(fake.requests().is_empty());
    other.request_close();
    assert_eq!(h.state().accounts().len(), 2);
    close(h);
}
