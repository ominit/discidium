use super::*;

fn token(h: &Harness) -> &str {
    &h.state().client().unwrap().token
}

fn connections(rt: &Runtime<State>) -> usize {
    rt.state.backend.replay.as_ref().unwrap().connections()
}

fn with_two_accounts() -> Harness {
    let mut h = in_general();
    h.click("status-picker");
    h.click("add-account");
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
    h.click("status-picker");
    h.click("add-account");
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
    assert!(h.texts().iter().any(|text| text == "Switch to You"));
    h.click("account-0");
    h.frames_until(connected);
    assert_eq!(token(&h), "replay");
    h.frames_until(|rt| connections(rt) == 1);

    h.click("open-settings");
    h.click("logout");
    h.frames_until(connected);
    assert_eq!(token(&h), "second");
    assert_eq!(h.state().other_accounts().count(), 0);
    h.frames_until(|rt| connections(rt) == 1);
}

#[test]
fn switching_back_returns_to_the_open_channel_and_its_draft() {
    let mut h = in_general();
    h.change(|state| state.composer_field().insert("half a thought"));
    h.click("status-picker");
    h.click("add-account");
    h.click("cancel-add");
    h.change(|state| {
        let second = SavedAccount {
            account: Account {
                kind: AccountKind::User,
                token: "second".to_owned(),
            },
            name: None,
        };
        state.parked.push(second.into());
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
        };
        state.parked.push(ada.into());
    });
    h.click("status-picker");
    assert!(h.texts().iter().any(|text| text == "Switch to Ada"));
}
