use rune::PointerButton;

use super::*;
use crate::snapshot::FriendsTab;

const GENERAL: ChannelId = ChannelId::new(2101);
const HELP: ChannelId = ChannelId::new(2102);
const ADA: ChannelId = ChannelId::new(5000);

fn client(h: &Harness) -> &ClientScreen {
    h.state().client().unwrap()
}

fn side_button(h: &mut Harness, button: PointerButton) {
    let (x, y) = h.place("main");
    h.rt.button_down(x, y, button);
    h.rt.button_up(x, y, button);
    h.rt.frame(0.0);
}

#[test]
fn title_buttons_and_mouse_buttons_share_history_across_servers_dms_and_friends() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    assert!(!client(&h).can_go_back());
    assert!(!client(&h).can_go_forward());
    h.click("friends-all");
    h.click("channel-5000");
    h.click("guild-2000");
    h.change(|state| assert!(state.open_link(ChannelId::new(4102), None)));
    h.rt.frame(0.0);
    assert_eq!(client(&h).place, Place::Guild(GuildId::new(4000)));

    h.click("go-back");
    assert_eq!(client(&h).channel, Some(GENERAL));
    side_button(&mut h, PointerButton::Back);
    assert_eq!(client(&h).place, Place::Home);
    assert_eq!(client(&h).channel, Some(ADA));
    h.click("go-back");
    assert_eq!(client(&h).channel, None);
    assert_eq!(client(&h).friends_tab, FriendsTab::All);
    h.click("go-back");
    assert_eq!(client(&h).friends_tab, FriendsTab::Online);
    assert!(!client(&h).can_go_back());

    side_button(&mut h, PointerButton::Forward);
    assert_eq!(client(&h).friends_tab, FriendsTab::All);
    h.click("go-forward");
    assert_eq!(client(&h).channel, Some(ADA));
    h.click("go-forward");
    assert_eq!(client(&h).channel, Some(GENERAL));
    h.click("go-forward");
    assert_eq!(client(&h).channel, Some(ChannelId::new(4102)));
    assert!(!client(&h).can_go_forward());
}

#[test]
fn reselecting_the_current_channel_keeps_forward_but_a_new_visit_replaces_it() {
    let mut h = in_general();
    h.change(|state| state.composer_field().insert("general draft"));
    h.click("channel-2102");
    h.change(|state| state.composer_field().insert("help draft"));
    h.click("go-back");
    h.click("guild-2000");
    assert_eq!(client(&h).composer.text, "general draft");
    h.click("go-forward");
    assert_eq!(client(&h).composer.text, "help draft");
    h.click("go-back");
    h.change(|state| state.open_mentioned(ChannelId::new(2110)));
    assert!(!client(&h).can_go_forward());
    h.change(State::go_forward);
    assert_eq!(client(&h).channel, Some(ChannelId::new(2110)));
    h.change(State::go_back);
    assert_eq!(client(&h).composer.text, "general draft");
    h.change(State::go_back);
    assert_eq!(client(&h).place, Place::Home);
}

#[test]
fn closed_dms_and_deleted_channels_are_skipped_in_both_directions() {
    let mut h = in_general();
    h.click("channel-2102");
    h.change(|state| {
        state.open_direct(ADA);
        state.select_channel(ChannelId::new(4102));
        state.close_dm(ADA);
    });
    servers::fake(h.state()).dispatch(
        "CHANNEL_DELETE",
        json!({"id": "2102", "guild_id": "2000", "type": 0}),
    );
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .channel(HELP)
            .is_none()
    });
    h.change(State::go_back);
    assert_eq!(client(&h).channel, Some(GENERAL));
    h.change(State::go_forward);
    assert_eq!(client(&h).channel, Some(ChannelId::new(4102)));
    assert!(!client(&h).can_go_forward());
}

#[test]
fn losing_access_to_the_only_forward_target_disables_forward() {
    let mut h = in_general();
    let lobby = ChannelId::new(4101);
    h.change(|state| {
        state.select_channel(lobby);
        state.go_back();
    });
    assert!(client(&h).can_go_forward());
    servers::fake(h.state()).dispatch(
        "GUILD_MEMBER_UPDATE",
        json!({"guild_id": "4000", "roles": [], "user": {"id": "1000", "username": "you"}}),
    );
    h.frames_until(|rt| {
        let cache = rt.state.client().unwrap().session.cache();
        !cache.can_view(cache.channel(lobby).unwrap())
    });
    assert!(!client(&h).can_go_forward());
    h.change(State::go_forward);
    assert_eq!(client(&h).channel, Some(GENERAL));
}

#[test]
fn a_parked_account_keeps_its_own_back_and_forward_entries() {
    let mut h = in_general();
    h.click("channel-2102");
    h.change(|state| {
        state.go_back();
        state.windows.parked_mut().push(
            SavedAccount {
                account: Account {
                    kind: AccountKind::User,
                    token: "second".to_owned(),
                },
                name: None,
                picture: None,
            }
            .into(),
        );
        state.switch_account(0);
    });
    h.frames_until(connected);
    assert!(!client(&h).can_go_back());
    assert!(!client(&h).can_go_forward());
    h.click("channel-5000");
    h.change(|state| state.switch_account(0));
    h.frames_until(connected);
    assert_eq!(client(&h).channel, Some(GENERAL));
    h.change(State::go_forward);
    assert_eq!(client(&h).channel, Some(HELP));
    h.change(State::go_back);
    h.change(State::go_back);
    assert_eq!(client(&h).channel, None);
    assert!(!client(&h).can_go_back());
}

#[test]
fn going_back_restores_the_reading_position() {
    let mut h = reading::scroll_back(49, 980.0, None);
    let rows = reading::visible(&h);
    h.click("channel-2101");
    h.click("go-back");
    h.rt.frame(0.5);
    reading::check(&h, &rows[0]);
}

#[test]
fn visiting_a_voice_channel_again_neither_joins_nor_leaves_a_call() {
    let mut h = voice::in_lounge();
    let before = voice::voice_states(&h.rt);
    h.click("go-back");
    assert_eq!(client(&h).channel, Some(GENERAL));
    assert!(h.state().call_here().is_some());
    h.click("go-forward");
    assert_eq!(client(&h).channel, Some(ChannelId::new(2201)));
    assert_eq!(voice::voice_states(&h.rt), before);
    h.click("leave-call");
    h.frames_until(|rt| rt.state.call_here().is_none());
    h.click("go-back");
    h.click("go-forward");
    assert_eq!(client(&h).channel, Some(ChannelId::new(2201)));
    assert!(h.state().call_here().is_none());
}
