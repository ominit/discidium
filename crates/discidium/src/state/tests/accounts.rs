use super::*;

mod windows;

fn token(h: &Harness) -> &str {
    &h.state().client().unwrap().token
}

fn connections(rt: &Runtime<State>) -> usize {
    rt.state.backend.replay.as_ref().unwrap().connections()
}

fn add_account(h: &mut Harness) {
    h.click("status-picker");
    h.click("user-accounts");
    h.click("manage-accounts");
    h.click("add-account");
}

fn with_two_accounts() -> Harness {
    let mut h = in_general();
    add_account(&mut h);
    h.click("token");
    h.rt.key(KeyEvent {
        key: Key::Text("second".into()),
        mods: Mods::default(),
    });
    h.click("login");
    h.frames_until(connected);
    h
}

#[test]
fn changing_your_mind_about_adding_an_account_keeps_the_first_connected() {
    let mut h = in_general();
    let before = h.state().client().unwrap().session.id();
    add_account(&mut h);
    h.click("cancel-add");
    assert_eq!(h.state().client().unwrap().session.id(), before);
    assert_eq!(connections(&h.rt), 1);
}

#[test]
fn only_the_account_in_use_is_connected() {
    let mut h = with_two_accounts();
    assert_eq!(token(&h), "second");
    h.frames_until(|rt| connections(rt) == 1);

    h.click("status-picker");
    h.click("user-accounts");
    assert!(h.rt.find("account-current").is_some());
    h.click("account-0");
    h.frames_until(connected);
    assert_eq!(token(&h), "replay");
    h.frames_until(|rt| connections(rt) == 1);

    h.click("open-settings");
    h.click("logout");
    h.frames_until(connected);
    assert_eq!(token(&h), "second");
    assert_eq!(h.state().accounts().len(), 1);
    h.frames_until(|rt| connections(rt) == 1);
}

#[test]
fn switching_back_returns_to_the_open_channel_and_its_draft() {
    let mut h = in_general();
    h.change(|state| state.composer_field().insert("half a thought"));
    add_account(&mut h);
    h.click("cancel-add");
    h.change(|state| {
        let second = SavedAccount {
            account: Account {
                kind: AccountKind::User,
                token: "second".to_owned(),
            },
            name: None,
            picture: None,
        };
        state.windows.parked_mut().push(second.into());
        state.switch_account(0);
    });
    h.frames_until(connected);
    assert_eq!(h.state().client().unwrap().channel, None);

    h.change(|state| state.switch_account(0));
    h.frames_until(connected);
    let client = h.state().client().unwrap();
    assert_eq!(client.channel, Some(ChannelId::new(2101)));
    assert_eq!(client.composer.text, "half a thought");
    h.frames_until(|rt| rt.find("msg-3002").is_some());
}

#[test]
fn switching_accounts_leaves_the_call() {
    let mut h = with_two_accounts();
    h.click("guild-2000");
    h.click("channel-2201");
    h.frames_until(|rt| rt.state.call().is_some());
    h.change(|state| state.switch_account(0));
    assert!(h.state().call().is_none());
    h.frames_until(|rt| connected(rt) && connections(rt) == 1);
}

#[test]
fn an_account_saved_without_a_name_borrows_it_from_people_already_known() {
    let mut h = in_general();
    h.change(|state| {
        let ada = SavedAccount {
            account: Account {
                kind: AccountKind::User,
                token: "MTAwMQ.a.b".to_owned(),
            },
            name: None,
            picture: None,
        };
        state.windows.parked_mut().push(ada.into());
    });
    let accounts = h.state().accounts();
    assert_eq!(accounts[1].name, "Ada");
    assert_eq!(accounts[1].parked, Some(0));
    assert_eq!(accounts[1].seed, 1001);
    assert!(accounts[1].picture.as_ref().unwrap().contains("face-1001"));
}

#[test]
fn a_parked_account_keeps_its_name_and_picture() {
    let mut h = with_two_accounts();
    let parked = h
        .state()
        .accounts()
        .into_iter()
        .find(|a| a.parked.is_some())
        .unwrap();
    assert_eq!(parked.name, "You");
    assert!(parked.picture.unwrap().contains("face-1000"));
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "USER_UPDATE",
        json!({"id": "1000", "username": "you", "global_name": "New name", "avatar": "other"}),
    );
    h.frames_until(|rt| rt.state.accounts()[0].name == "New name");
    assert!(
        h.state().accounts()[0]
            .picture
            .as_ref()
            .unwrap()
            .contains("other")
    );
}

#[test]
fn logging_out_of_another_account_keeps_this_one() {
    let mut h = with_two_accounts();
    let session = h.state().client().unwrap().session.id();
    h.click("status-picker");
    h.click("user-accounts");
    h.click("manage-accounts");
    assert!(h.rt.find("user-card").is_none());
    h.click("log-out-0");
    assert_eq!(h.state().accounts().len(), 1);
    assert_eq!(h.state().client().unwrap().session.id(), session);
    assert!(h.rt.find("accounts").is_some());
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.rt.frame(0.5);
    assert!(h.rt.find("accounts").is_none());
}

#[test]
fn duplicate_display_names_have_distinct_switch_and_logout_labels() {
    let mut h = in_general();
    h.change(|state| {
        state.windows.parked_mut().push(
            SavedAccount {
                account: Account {
                    kind: AccountKind::User,
                    token: "MTAwMQ.a.b".to_owned(),
                },
                name: Some("You".into()),
                picture: None,
            }
            .into(),
        );
    });
    h.click("status-picker");
    h.click("user-accounts");
    let label = |h: &Harness, key: &str| {
        h.rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap()
            .accessible_name
            .unwrap()
    };
    assert_eq!(label(&h, "account-current"), "You · 1000");
    assert_eq!(label(&h, "account-0"), "You · 1001");
    h.click("manage-accounts");
    assert_eq!(label(&h, "log-out-current"), "Log out of You · 1000");
    assert_eq!(label(&h, "log-out-0"), "Log out of You · 1001");
}
