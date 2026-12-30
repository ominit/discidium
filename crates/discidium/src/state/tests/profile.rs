use discidium_core::model::UserId;
use rune::ElementInfo;

use super::*;
use crate::state::profile::{Delivery, ProfileTab};

const ADA: UserId = UserId::new(1001);
const GAP: f32 = 8.0;

fn element(h: &Harness, key: &str) -> ElementInfo {
    let mut found = h.rt.elements().into_iter();
    found
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn rect(h: &Harness, key: &str) -> [f32; 4] {
    element(h, key).target
}

fn has_text(h: &Harness, wanted: &str) -> bool {
    h.texts().iter().any(|text| text == wanted)
}

fn members() -> Harness {
    let mut h = in_general();
    h.frames_until(|rt| rt.find("member-1003").is_some());
    h
}

fn loaded(h: &mut Harness) {
    h.frames_until(|rt| {
        let profile = rt.state.client().unwrap().snapshot.profile.as_ref();
        profile.is_some_and(|profile| !profile.created.is_empty() && profile.banner.is_some())
    });
}

fn click_at(h: &mut Harness, key: &str, across: f32) {
    h.rt.frame(0.5);
    let [x, y, w, height] = rect(h, key);
    let (x, y) = (x + w * across, y + height / 2.0);
    h.rt.pointer_down(x, y);
    h.rt.pointer_up(x, y);
    h.rt.frame(0.5);
}

fn is_beside_members(h: &Harness, window: (f32, f32)) {
    let [x, y, w, height] = rect(h, "profile");
    let list = rect(h, "members")[0];
    assert!((x + w - (list - GAP)).abs() < 0.6, "{x} + {w}, list {list}");
    assert!(y >= 0.0 && y + height <= window.1, "{y} + {height}");
}

#[test]
fn from_the_member_list_the_card_always_sits_beside_the_list() {
    let mut h = members();
    for window in [(1200.0, 760.0), (1000.0, 480.0), (1900.0, 1000.0)] {
        h.rt.core_mut().set_viewport(window, 1.0);
        for person in ["1001", "1002", "1003", "1004"] {
            let mut lefts = Vec::new();
            for across in [0.05, 0.5, 0.95] {
                click_at(&mut h, &format!("member-{person}"), across);
                is_beside_members(&h, window);
                lefts.push(rect(&h, "profile")[0]);
                h.change(State::close_profile);
            }
            assert!(lefts.iter().all(|left| (left - lefts[0]).abs() < 0.01));
        }
    }
}

#[test]
fn the_card_stays_put_while_it_fills_in() {
    let mut h = members();
    click_at(&mut h, "member-1001", 0.5);
    let before = rect(&h, "profile")[0];
    loaded(&mut h);
    h.rt.frame(0.5);
    is_beside_members(&h, (1200.0, 760.0));
    assert!((rect(&h, "profile")[0] - before).abs() < 0.01);
}

#[test]
fn from_a_message_the_card_opens_beside_the_name_wherever_it_is_clicked() {
    let mut h = members();
    h.rt.core_mut().set_viewport((1200.0, 760.0), 1.0);
    for key in ["author-3005", "avatar-3005"] {
        for across in [0.05, 0.5, 0.95] {
            click_at(&mut h, key, across);
            let [x, y, w, _] = rect(&h, key);
            let [left, top, _, height] = rect(&h, "profile");
            assert!(
                (left - (x + w + GAP)).abs() < 0.6,
                "{left} beside {x} + {w}"
            );
            let lowest = 760.0 - GAP - height;
            assert!((top - y.min(lowest)).abs() < 0.6, "{top} level with {y}");
            h.change(State::close_profile);
        }
    }
}

#[test]
fn a_mention_in_the_message_box_opens_the_card_above_itself() {
    let mut h = members();
    h.click("composer");
    for typed in ["@gr", "or @gr"] {
        h.rt.key(KeyEvent {
            key: Key::Text(typed.into()),
            mods: Mods::default(),
        });
        h.frames_until(|rt| rt.find("completion-0").is_some());
        h.rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        h.rt.frame(0.5);
    }
    let [left, top, ..] = rect(&h, "composer");
    let mut lefts = std::collections::BTreeSet::new();
    for step in 0_u8..40 {
        let (x, y) = (left + f32::from(step) * 5.0, top + 10.0);
        h.rt.pointer_move(x, y);
        h.rt.pointer_down(x, y);
        h.rt.pointer_up(x, y);
        h.rt.frame(0.5);
        if h.rt.find("profile").is_none() {
            continue;
        }
        let [card, y, _, height] = rect(&h, "profile");
        assert!(card <= x + 0.6, "{card} starts at the mention under {x}");
        assert!(y + height <= top, "above the message box");
        lefts.insert(format!("{card:.0}"));
        h.change(State::close_profile);
        h.rt.frame(0.5);
    }
    assert_eq!(lefts.len(), 2, "one place for each mention: {lefts:?}");
}

#[test]
fn a_click_near_the_right_edge_flips_the_card() {
    let mut h = in_general();
    let spot = Spot {
        x: 1100.0,
        y: 740.0,
    };
    h.change(|state| state.open_profile(ADA, spot.into()));
    h.rt.frame(0.5);
    let [x, y, w, height] = rect(&h, "profile");
    assert!(x + w < spot.x && x + w > spot.x - 20.0);
    assert!(y >= 0.0 && y + height <= 760.0 - GAP + 0.6);
}

#[test]
fn the_card_shows_everything_the_demo_has() {
    let mut h = members();
    h.click("member-1001");
    loaded(&mut h);
    h.rt.frame(0.5);
    for text in [
        "ada",
        "she/her",
        "3 mutual friends",
        "2 mutual servers",
        "Playing",
        "Block Game",
        "Building a lighthouse",
        "Maintainer",
        "About me",
    ] {
        assert!(has_text(&h, text), "{text} in {:?}", h.texts());
    }
    let labels: Vec<String> =
        h.rt.elements()
            .into_iter()
            .filter_map(|element| element.label)
            .collect();
    assert!(labels.iter().any(|label| label == "Active Developer"));
    assert!(h.texts().iter().any(|text| text.ends_with("elapsed")));
}

#[test]
fn a_crowded_card_keeps_inside_its_edges() {
    let mut h = members();
    h.click("member-1001");
    loaded(&mut h);
    h.change(|state| {
        let client = state.client_mut().unwrap();
        let profile = client.snapshot.profile.as_mut().unwrap();
        profile.name = "A name that goes on and on without ever stopping".to_owned();
        let friend = profile.mutual_friends[0].clone();
        profile.mutual_friends = vec![friend; 1234];
        profile.roles[0].0 = "A role name that goes on and on without ever stopping".to_owned();
    });
    h.rt.frame(0.5);
    let [x, _, w, _] = rect(&h, "profile");
    for element in h.rt.elements() {
        let inside = element.path.contains("/profile/") && element.role != "none";
        let [left, _, width, _] = element.target;
        if inside && width > 0.0 {
            assert!(
                left >= x - 0.6 && left + width <= x + w + 0.6,
                "{} is {left} + {width} in {x} + {w}",
                element.path
            );
        }
    }
    let [left, _, width, _] = rect(&h, "profile-servers");
    assert!(left + width <= x + w - 15.0);
}

#[test]
fn a_message_is_sent_from_the_card_without_leaving_the_channel() {
    let mut h = members();
    h.click("member-1001");
    h.click("profile-message");
    h.rt.key(KeyEvent {
        key: Key::Text("tea?".into()),
        mods: Mods::default(),
    });
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    let path = "/channels/5000/messages";
    h.frames_until(|rt| !posted(rt, "POST", path).is_empty());
    assert_eq!(posted(&h.rt, "POST", path)[0]["content"], "tea?");
    h.frames_until(|rt| rt.find("profile-open-chat").is_some());
    let client = h.state().client().unwrap();
    assert_eq!(client.channel, Some(ChannelId::new(2101)));
    assert!(client.profile.as_ref().unwrap().message.text.is_empty());
    h.click("profile-open-chat");
    h.frames_until(|rt| rt.state.client().unwrap().channel == Some(ChannelId::new(5000)));
    assert!(h.rt.find("profile").is_none());
}

#[test]
fn a_message_that_fails_comes_back_to_the_box() {
    let mut h = members();
    h.state().backend.replay.as_ref().unwrap().respond(
        "POST",
        "/channels/5000/messages",
        403,
        json!({"message": "Cannot send messages to this user", "code": 50007}),
    );
    h.click("member-1001");
    h.change(|state| state.profile_message().insert("tea?"));
    h.change(State::send_from_profile);
    h.frames_until(|rt| {
        let open = rt.state.client().unwrap().profile.as_ref().unwrap();
        matches!(open.delivery, Delivery::Failed(_))
    });
    let open = h.state().client().unwrap().profile.as_ref().unwrap();
    assert_eq!(open.message.text, "tea?");
}

#[test]
fn escape_closes_the_emoji_picker_then_the_menu_then_the_card() {
    let mut h = members();
    h.click("member-1001");
    h.click("profile-emoji");
    h.frames_until(|rt| rt.find("emoji-search").is_some());
    let escape = |h: &mut Harness| {
        h.rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        h.rt.frame(0.5);
    };
    escape(&mut h);
    assert!(h.state().client().unwrap().emoji.is_none());
    assert!(h.rt.find("profile").is_some());
    h.click("profile-more");
    h.frames_until(|rt| rt.find("profile-menu").is_some());
    escape(&mut h);
    assert!(h.rt.find("profile-menu").is_none());
    assert!(h.rt.find("profile").is_some());
    escape(&mut h);
    assert!(h.rt.find("profile").is_none());
}

#[test]
fn picked_emoji_land_in_the_card_and_not_the_composer() {
    let mut h = members();
    h.click("member-1001");
    h.click("profile-emoji");
    h.frames_until(|rt| rt.find("emoji-search").is_some());
    h.change(|state| state.emoji_field().insert("fire"));
    h.frames_until(|rt| rt.find("emoji-🔥").is_some());
    h.click("emoji-🔥");
    let client = h.state().client().unwrap();
    assert_eq!(client.profile.as_ref().unwrap().message.text, "🔥");
    assert!(client.composer.text.is_empty());
}

#[test]
fn the_menu_has_the_rare_actions() {
    let mut h = members();
    h.click("member-1001");
    h.click("profile-more");
    for key in [
        "profile-view-full",
        "profile-chat",
        "profile-unfriend",
        "profile-block",
        "profile-copy-id",
    ] {
        assert!(h.rt.find(key).is_some(), "{key}");
    }
    h.click("profile-unfriend");
    h.click("confirm-yes");
    let path = "/users/@me/relationships/1001";
    h.frames_until(|rt| !posted(rt, "DELETE", path).is_empty());
}

#[test]
fn the_picture_and_the_mutual_line_open_the_full_profile() {
    let mut h = members();
    let tab = |h: &Harness| h.state().client().unwrap().profile.as_ref().unwrap().full;
    h.click("member-1001");
    loaded(&mut h);
    h.click("profile-picture");
    assert_eq!(tab(&h), Some(ProfileTab::About));
    assert!(has_text(&h, "ada-example"));
    assert!(has_text(&h, "GitHub"));
    assert!(has_text(&h, "Spotify"));
    assert!(h.rt.find("connection-verified-0").is_some());
    h.click("profile-tab-activity");
    assert!(has_text(&h, "Building a lighthouse"));
    h.click("profile-tab-servers");
    assert!(h.rt.find("profile-server-4000").is_some());
    h.click("profile-close");
    assert!(h.rt.find("profile-full").is_none());

    h.click("member-1001");
    h.click("profile-friends");
    assert_eq!(tab(&h), Some(ProfileTab::Friends));
    h.click("profile-friend-1002");
    let open = h.state().client().unwrap().profile.as_ref().unwrap();
    assert_eq!(open.user, UserId::new(1002));
    h.change(State::close_profile);

    h.click("member-1001");
    h.click("profile-servers");
    h.click("profile-server-4000");
    let place = h.state().client().unwrap().place;
    assert_eq!(place, Place::Guild(GuildId::new(4000)));
    assert!(h.state().client().unwrap().profile.is_none());
}

#[test]
fn the_activity_tab_disappears_when_the_last_activity_ends() {
    let mut h = in_general();
    h.change(|s| s.show_full_profile(ADA, ProfileTab::About));
    loaded(&mut h);
    h.frames_until(|rt| rt.find("profile-tab-activity").is_some());
    h.click("profile-tab-activity");
    assert!(h.rt.find("profile-pane-Activity").is_some());
    let update = |h: &Harness, activities: serde_json::Value| {
        servers::fake(h.state()).dispatch(
            "PRESENCE_UPDATE",
            json!({"user": {"id": "1001"}, "status": "online", "activities": activities}),
        );
    };
    update(&h, json!([]));
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .snapshot
            .profile
            .as_ref()
            .unwrap()
            .playing
            .is_empty()
    });
    h.rt.frame(0.5);
    assert!(h.rt.find("profile-tab-activity").is_none());
    assert!(h.rt.find("profile-pane-About").is_some());
    update(&h, json!([{"type": 0, "name": "Celeste"}]));
    h.frames_until(|rt| rt.find("profile-tab-activity").is_some());
    assert!(h.rt.find("profile-pane-About").is_some());
    h.click("profile-tab-activity");
    assert!(has_text(&h, "Celeste"));
}

#[test]
fn profile_connections_fit_and_link_to_the_right_accounts_in_a_short_window() {
    let mut h = in_general();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.rt.frame(0.5);
    h.change(|s| s.show_full_profile(ADA, ProfileTab::About));
    loaded(&mut h);
    h.rt.frame(0.5);
    let [x, y, w, height] = rect(&h, "profile-pane-About");
    let [_, tab_y, _, tab_height] = rect(&h, "profile-tab-about");
    assert!(y >= tab_y + tab_height + 7.0);
    h.rt.wheel(x + 100.0, y + 20.0, -2000.0);
    h.rt.frame(0.5);
    let [left, top, width, row] = element(&h, "profile-connection-0").rect;
    let [right, second, other, _] = element(&h, "profile-connection-1").rect;
    assert!(left >= x && left + width < right && right + other <= x + w);
    assert_eq!(top, second);
    let [_, note_top, _, note_height] = element(&h, "profile-note").rect;
    assert!(note_top >= top + row && note_top + note_height <= y + height);
    assert!(
        top >= y && top + row <= y + height,
        "row {top}+{row}, pane {y}+{height}"
    );
    assert!(h.rt.take_url_requests().is_empty());
    h.click("profile-connection-0");
    assert_eq!(h.rt.take_url_requests(), ["https://github.com/ada-example"]);
    h.click("profile-connection-1");
    assert_eq!(
        h.rt.take_url_requests(),
        ["https://open.spotify.com/user/2"]
    );
}

#[test]
fn the_demo_draws_its_own_pictures() {
    let mut h = Harness::with_pictures();
    h.frames_until(connected);
    h.change(|state| state.open_profile(ADA, Spot::default().into()));
    h.frames_until(|rt| {
        let profile = rt.state.client().unwrap().snapshot.profile.as_ref();
        profile.is_some_and(|profile| {
            profile.banner.is_some()
                && profile
                    .images()
                    .all(|(url, _)| rt.state.images.get(&url).is_some())
        })
    });
}

#[test]
fn a_bot_gets_the_card_without_friends_or_blocking() {
    let mut recording = Recording::demo();
    for entry in &mut recording.entries {
        if let discidium_replay::Entry::GatewayReceived { payload } = entry
            && let Some(me) = payload.pointer_mut("/d/user")
        {
            me["bot"] = json!(true);
        }
    }
    let mut h = Harness::with(recording);
    h.frames_until(connected);
    h.change(|state| state.screen = Screen::Starting);
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.respond("GET", "/applications/@me", 200, json!({"flags": 0}));
    h.change(|state| state.sign_in(AccountKind::Bot, "bot".to_owned()));
    h.frames_until(connected);
    h.click("guild-2000");
    h.change(|state| state.open_profile(ADA, Spot::default().into()));
    loaded(&mut h);
    h.rt.frame(0.5);
    assert!(h.rt.find("profile-message").is_some());
    assert!(h.rt.find("profile-friends").is_none());
    let shown = h
        .state()
        .client()
        .unwrap()
        .snapshot
        .profile
        .clone()
        .unwrap();
    assert_eq!(shown.status, None, "a bot without presences can't tell");
    h.click("profile-more");
    assert!(h.rt.find("profile-copy-id").is_some());
    assert!(h.rt.find("profile-block").is_none());
    assert!(h.rt.find("profile-unfriend").is_none());
}

#[test]
fn the_card_is_full_from_the_first_frame_in_another_server() {
    let mut h = members();
    h.click("member-1001");
    loaded(&mut h);
    let before = h.state().client().unwrap().snapshot.profile.clone();
    let before = before.unwrap();
    h.change(|state| state.select_guild(GuildId::new(4000)));
    h.frames_until(|rt| {
        let client = rt.state.client().unwrap();
        client.place == Place::Guild(GuildId::new(4000)) && client.profile.is_none()
    });
    let shown = h.change(|state| {
        state.open_profile(ADA, Spot::default().into());
        state.client().unwrap().snapshot.profile.clone().unwrap()
    });
    assert_eq!(shown.banner, before.banner);
    assert_eq!(shown.bio, before.bio);
    assert_eq!(shown.badges, before.badges);
    assert_eq!(shown.mutual_friends, before.mutual_friends);
    assert_ne!(shown.roles, before.roles, "roles belong to the server");
    h.rt.frame(0.0);
    for text in [
        "she/her",
        "3 mutual friends",
        "2 mutual servers",
        "About me",
    ] {
        assert!(has_text(&h, text), "{text} in {:?}", h.texts());
    }
}

#[test]
fn the_large_profile_picture_redraws_once_when_decoding_finishes() {
    let mut h = members();
    h.click("member-1001");
    loaded(&mut h);
    h.change(|s| {
        let client = s.client().unwrap();
        let url = client
            .snapshot
            .profile
            .as_ref()
            .unwrap()
            .picture
            .clone()
            .unwrap();
        assert!(!s.profile_picture_ready());
        s.images.loaded(
            url.clone(),
            b"<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'/>".to_vec(),
        );
        s.images.get(&url).unwrap().wait().unwrap();
        assert!(s.profile_picture_ready());
        assert!(!s.profile_picture_ready());
    });
}
