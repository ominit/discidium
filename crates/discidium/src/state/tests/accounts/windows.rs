use super::*;

fn pop_out(h: &mut Harness) -> Runtime<State> {
    let (_, app) = h.change(|state| state.account_window(0)).unwrap();
    let mut other = app
        .headless_runtime_with_on_ready(crate::placement::DEFAULT_SIZE, rune::Env::new(true, 1.0));
    h.frames_until(|rt| {
        other.frame(1.0 / 60.0);
        connected(&mut other) && connections(rt) == 2
    });
    other
}

#[test]
fn a_notification_cannot_follow_an_account_switch_to_the_same_guild() {
    let mut h = with_two_accounts();
    let session = h.state().client().unwrap().session.id();
    h.change(|state| state.switch_account(0));
    h.frames_until(connected);
    let target = ChannelId::new(2102);
    assert!(
        h.state()
            .client()
            .unwrap()
            .session
            .cache()
            .channel(target)
            .is_some()
    );
    h.change(|state| {
        state.receive(Inbox::OpenChannel {
            session,
            channel: target,
            activation: None,
        });
    });
    assert_eq!(
        h.state().client().unwrap().channel,
        Some(ChannelId::new(2101))
    );
}

#[test]
fn a_notification_returns_to_the_account_behind_login_and_activates_its_window() {
    let mut h = with_two_accounts();
    let mut other = pop_out(&mut h);
    let app = other.state.talk.app.clone().unwrap();
    let session = other.state.client().unwrap().session.id();
    other.update(|state, _| {
        state.add_account();
        state.receive(Inbox::OpenChannel {
            session,
            channel: ChannelId::new(9999),
            activation: Some("stale".into()),
        });
        assert!(state.login_form().is_some());
        assert!(app.shared.core.take_window().window.is_none());
        state.receive(Inbox::OpenChannel {
            session,
            channel: ChannelId::new(2102),
            activation: Some("focus".into()),
        });
        assert_eq!(
            app.shared.core.take_activation_token().as_deref(),
            Some("focus")
        );
    });
    assert_eq!(
        other.state.client().unwrap().channel,
        Some(ChannelId::new(2102))
    );
    assert_eq!(h.state().client().unwrap().channel, None);
    other.request_close();
}

#[test]
fn closing_the_other_window_makes_its_account_available_from_login() {
    let mut h = with_two_accounts();
    let mut other = pop_out(&mut h);
    h.change(State::logout);
    h.rt.frame(0.5);
    assert!(h.state().login_form().is_some());
    assert!(h.rt.find("cancel-add").is_none());
    other.request_close();
    h.frames_until(|rt| rt.find("cancel-add").is_some());
    h.click("cancel-add");
    h.frames_until(connected);
    assert_eq!(token(&h), "replay");
}

fn with_saved_draft() -> Harness {
    let mut h = in_general();
    h.change(|s| {
        s.client_mut().unwrap().token = "MTAwMA.old".to_owned();
        s.composer_field().insert("unfinished");
        s.add_account();
        s.sign_in(AccountKind::User, "second".to_owned());
    });
    h.frames_until(connected);
    h.change(|s| {
        s.add_account();
        s.sign_in(AccountKind::User, "MTAwMA.new".to_owned());
    });
    h
}

#[test]
fn signing_in_again_replaces_a_saved_login_only_after_connecting() {
    let mut h = with_saved_draft();
    let saved = || h.state().windows.saved();
    assert!(saved().iter().any(|s| s.account.token == "MTAwMA.old"));
    assert!(!saved().iter().any(|s| s.account.token == "MTAwMA.new"));
    h.frames_until(connected);
    assert_eq!(token(&h), "MTAwMA.new");
    let saved = h.state().windows.saved();
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().any(|s| s.account.token == "MTAwMA.new"));
    assert!(!saved.iter().any(|s| s.account.token == "MTAwMA.old"));
    let client = h.state().client().unwrap();
    assert_eq!(client.channel, Some(ChannelId::new(2101)));
    assert_eq!(client.composer.text, "unfinished");
}

#[test]
fn a_failed_replacement_keeps_the_previous_account_and_draft() {
    let mut h = with_saved_draft();
    h.change(|state| {
        let id = state.client().unwrap().session.id();
        state.client_event(
            id,
            ClientEvent::Connection(ConnectionState::Failed {
                reason: "failed".to_owned(),
            }),
        );
    });
    assert!(h.state().login_form().is_some());
    let saved = h.state().windows.saved();
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().any(|s| s.account.token == "MTAwMA.old"));
    h.change(State::cancel_add_account);
    h.frames_until(connected);
    assert_eq!(token(&h), "MTAwMA.old");
    assert_eq!(h.state().client().unwrap().composer.text, "unfinished");
}

#[test]
fn the_pop_out_button_opens_the_other_account_without_switching() {
    let mut h = with_two_accounts();
    let original = h.state().client().unwrap().session.id();
    h.click("status-picker");
    h.click("user-accounts");
    assert!(h.rt.find("pop-out-account-current").is_none());
    h.click("pop-out-account-0");
    assert_eq!(h.state().client().unwrap().session.id(), original);
    assert!(h.state().client().unwrap().user_card.is_none());
    assert_eq!(h.state().accounts().len(), 1);
    assert_eq!(h.state().windows.saved().len(), 2);
}

#[test]
fn closing_the_pop_out_returns_its_account_and_draft_to_the_switcher() {
    let mut h = with_two_accounts();
    let original = h.state().client().unwrap().session.id();
    let mut other = pop_out(&mut h);
    assert_eq!(other.state.client().unwrap().token, "replay");
    assert_eq!(
        other.state.client().unwrap().channel,
        Some(ChannelId::new(2101))
    );
    other.update(|state, _| {
        state
            .composer_field()
            .insert("a draft in the second window");
    });
    assert!(h.change(|state| state.account_window(0)).is_none());
    h.change(|state| {
        state.add_account();
        state.sign_in(AccountKind::User, "replay".to_owned());
    });
    assert_eq!(h.state().client().unwrap().session.id(), original);
    assert_eq!(h.state().windows.saved().len(), 2);
    other.request_close();
    h.frames_until(|rt| connections(rt) == 1);
    assert_eq!(h.state().client().unwrap().session.id(), original);
    assert_eq!(h.state().windows.saved().len(), 2);
    h.change(|state| state.switch_account(0));
    h.frames_until(connected);
    assert_eq!(token(&h), "replay");
    assert_eq!(
        h.state().client().unwrap().composer.text,
        "a draft in the second window"
    );
}

#[test]
fn windows_share_devices_but_mute_and_deafen_only_their_own_call() {
    let mut h = with_two_accounts();
    h.change(|state| {
        state.change_settings(|settings| settings.voice.input = Some("Desk mic".into()));
        state.toggle_microphone();
        state.toggle_deafen();
        state.join_voice(ChannelId::new(2201));
    });
    h.frames_until(|rt| rt.state.call_here().is_some());
    let mut other = pop_out(&mut h);
    let audio = other.state.audio_settings();
    assert_eq!(audio.input.as_deref(), Some("Desk mic"));
    assert!(!audio.muted && !audio.deafened);

    let revision = h.state().account_revision();
    other.update(|state, _| {
        state.toggle_microphone();
        assert_eq!(state.account_revision(), revision);
        state.change_settings(|settings| settings.voice.output = Some("Headset".into()));
    });
    h.rt.frame(0.0);
    let audio = h.state().audio_settings();
    assert_eq!(audio.output.as_deref(), Some("Headset"));
    assert!(audio.muted && audio.deafened);
    let call = h.state().call_here().unwrap();
    assert!(call.muted && call.deafened);

    h.change(|state| {
        state.toggle_microphone();
        state.change_settings(|settings| settings.voice.input_volume = 50);
    });
    other.frame(0.0);
    let audio = other.state.audio_settings();
    assert!((audio.input_volume - 0.5).abs() < f32::EPSILON);
    assert!(audio.muted && !audio.deafened);
    other.request_close();
}

#[test]
fn both_windows_share_preferences_and_either_can_close_first() {
    let mut h = with_two_accounts();
    h.change(|state| state.change_settings(|settings| settings.sidebar_width = 312));
    let mut other = pop_out(&mut h);
    assert_eq!(other.state.settings.sidebar_width, 312);
    other.update(|state, _| state.change_settings(|settings| settings.sidebar_width = 280));
    h.change(|state| state.change_settings(|settings| settings.typing_button = true));
    other.frame(0.0);
    assert_eq!(h.state().settings.sidebar_width, 280);
    assert_eq!(h.state().settings, other.state.settings);
    let session = other.state.client().unwrap().session.id();
    h.rt.request_close();
    other.frame(0.0);
    assert_eq!(other.state.client().unwrap().session.id(), session);
    assert_eq!(other.state.accounts().len(), 2);
    other.update(|state, _| state.log_out_of(Some(0)));
    assert_eq!(other.state.windows.saved().len(), 1);
    assert_eq!(other.state.windows.saved()[0].account.token, "replay");
    other.request_close();
}

#[test]
fn another_window_cannot_log_out_an_account_that_moved_into_a_stale_row() {
    let mut h = with_two_accounts();
    let mut other = pop_out(&mut h);
    for name in ["first", "second parked"] {
        h.rt.state.windows.parked_mut().push(
            SavedAccount {
                account: Account {
                    kind: AccountKind::User,
                    token: name.to_owned(),
                },
                name: Some(name.to_owned()),
                picture: None,
            }
            .into(),
        );
    }
    h.change(|state| state.manage_accounts(true));
    let (x, y) = h.point_at("log-out-0");
    h.rt.pointer_down(x, y);
    other.update(|state, _| state.log_out_of(Some(0)));
    h.rt.pointer_up(x, y);
    h.rt.frame(0.0);
    assert_eq!(h.state().windows.parked().len(), 1);
    assert_eq!(
        h.state().windows.parked()[0].saved.name.as_deref(),
        Some("second parked")
    );
    other.request_close();
}

#[test]
fn closing_before_the_first_frame_returns_the_account_without_connecting() {
    let mut h = with_two_accounts();
    h.frames_until(|rt| connections(rt) == 1);
    let (_, app) = h.change(|state| state.account_window(0)).unwrap();
    let mut other = app
        .headless_runtime_with_on_ready(crate::placement::DEFAULT_SIZE, rune::Env::new(true, 1.0));
    assert!(other.state.client().is_none());
    assert_eq!(h.state().windows.saved().len(), 2);
    other.request_close();
    assert_eq!(h.state().accounts().len(), 2);
    assert_eq!(connections(&h.rt), 1);
}
