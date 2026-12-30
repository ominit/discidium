use discidium_core::model::{ClientStatus, UserId};

use super::*;
use crate::snapshot::Platform;

fn has_text(rt: &Runtime<State>, wanted: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(wanted))
}

fn person(id: usize) -> serde_json::Value {
    json!({"member": {
        "user": {"id": id.to_string(), "username": format!("person{id}")},
        "roles": [], "presence": {"status": "online"},
    }})
}

fn block(first: usize) -> serde_json::Value {
    let rows: Vec<_> = (first..first + 100)
        .map(|row| {
            if row == 0 {
                json!({"group": {"id": "online", "count": 900}})
            } else {
                person(10_000 + row)
            }
        })
        .collect();
    json!({
        "guild_id": "2000", "id": "everyone", "member_count": 900, "online_count": 900,
        "groups": [{"id": "online", "count": 900}],
        "ops": [{"op": "SYNC", "range": [first, first + 99], "items": rows}],
    })
}

#[test]
fn scrolling_the_member_list_loads_the_people_there() {
    let mut h = in_general();
    let send = |h: &Harness, first| {
        h.state()
            .backend
            .replay
            .as_ref()
            .unwrap()
            .dispatch("GUILD_MEMBER_LIST_UPDATE", block(first));
    };
    send(&h, 0);
    h.frames_until(|rt| rt.find("member-10001").is_some());
    let (x, y) = h.rt.find("member-10005").unwrap();
    h.rt.pointer_move(x, y);
    h.rt.wheel(x, y, -45.0 * 450.0);
    h.frames_until(|rt| rt.find("member-row-455").is_some());
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .sent()
            .iter()
            .any(|payload| {
                payload["d"]["subscriptions"]["2000"]["channels"]["2101"]
                    == json!([[0, 99], [400, 499]])
            })
    });
    send(&h, 400);
    h.frames_until(|rt| rt.find("member-10455").is_some());
    assert!(h.rt.find("member-row-455").is_none());
}

#[test]
fn the_member_list_shows_real_counts_and_games() {
    let mut h = in_general();
    let listed = |id: &str, status: &str, activities: serde_json::Value| {
        json!({"member": {
            "user": {"id": id, "username": format!("person{id}")},
            "roles": [],
            "presence": {
                "user": {"id": id}, "status": status,
                "client_status": {}, "activities": activities,
            },
        }})
    };
    let status = json!({"type": 4, "name": "Custom Status", "emoji": {"name": "leaf", "id": "77"}});
    let send = |h: &Harness, ops: serde_json::Value| {
        h.state().backend.replay.as_ref().unwrap().dispatch(
            "GUILD_MEMBER_LIST_UPDATE",
            json!({
                "guild_id": "2000", "id": "everyone", "member_count": 3, "online_count": 1,
                "groups": [{"id": "online", "count": 1}, {"id": "offline", "count": 2}],
                "ops": ops,
            }),
        );
    };
    send(
        &h,
        json!([{"op": "SYNC", "range": [0, 99], "items": [
            {"group": {"id": "online"}},
            listed("1000", "dnd", json!([status])),
            {"group": {"id": "offline"}},
            listed("7001", "offline", json!([])),
            listed("7002", "offline", json!([])),
        ]}]),
    );
    h.frames_until(|rt| has_text(rt, "Offline — 2"));
    assert!(has_text(&h.rt, "Online — 1"));
    assert!(!has_text(&h.rt, "Playing Celeste"));

    let game = json!({"type": 0, "name": "Celeste"});
    send(
        &h,
        json!([{"op": "UPDATE", "index": 1, "item": listed("1000", "dnd", json!([status, game]))}]),
    );
    h.frames_until(|rt| has_text(rt, "Playing Celeste"));
}

fn update_platforms(h: &Harness, web: &str) {
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "PRESENCE_UPDATE",
        json!({
            "user": {"id": "1001"}, "guild_id": "2000", "status": "online",
            "client_status": {"desktop": "online", "mobile": "idle", "web": web, "embedded": "online"},
        }),
    );
}

fn indicator(rt: &Runtime<State>, row: &str, label: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| {
        !e.exiting
            && e.role == "img"
            && e.path.contains(row)
            && e.accessible_name.as_deref() == Some(label)
    })
}

fn check_indicators(rt: &Runtime<State>, row: &str) -> f32 {
    let p = crate::palette::Palette::dark();
    let mut right = 0.0;
    for (label, color) in [
        ("Desktop: Online", p.online),
        ("Mobile: Idle", p.idle),
        ("Web: Do Not Disturb", p.dnd),
        ("Console: Online", p.online),
    ] {
        let badge = indicator(rt, row, label).unwrap();
        assert_eq!(badge.text_color, Some(color), "{label} in {row}");
        let [x, _, width, _] = badge.visible;
        assert!(
            width >= 12.0 && x >= right,
            "{label} in {row}: {:?}",
            badge.visible
        );
        right = x + width;
    }
    right
}

#[test]
fn platform_indicators_follow_each_session_in_member_and_message_rows() {
    let mut h = in_general();
    h.frames_until(|rt| rt.find("member-1001").is_some());
    h.change(|state| state.change_settings(|settings| settings.platform_indicators = true));
    let rows = ["member-1001/", "msg-3003/"];
    update_platforms(&h, "dnd");
    h.frames_until(|rt| indicator(rt, rows[0], "Web: Do Not Disturb").is_some());
    h.rt.frame(0.5);
    for row in rows {
        check_indicators(&h.rt, row);
    }
    h.change(|state| state.change_settings(|settings| settings.compact = true));
    h.rt.frame(0.5);
    check_indicators(&h.rt, rows[1]);
    update_platforms(&h, "idle");
    h.frames_until(|rt| {
        rows.iter()
            .all(|row| indicator(rt, row, "Web: Idle").is_some())
    });
    for row in rows {
        assert!(indicator(&h.rt, row, "Web: Do Not Disturb").is_none());
    }
    h.change(|state| state.change_settings(|settings| settings.platform_indicators = false));
    h.rt.frame(0.5);
    for row in rows {
        assert!(indicator(&h.rt, row, "Web: Idle").is_none());
        assert!(indicator(&h.rt, row, "Desktop: Online").is_none());
    }
}

const DM: &str = "channel-5000/";

fn many_dms() -> Harness {
    let mut recording = Recording::demo();
    for entry in &mut recording.entries {
        if let discidium_replay::Entry::GatewayReceived { payload } = entry
            && payload["t"] == "READY"
        {
            let dms = payload["d"]["private_channels"].as_array_mut().unwrap();
            dms.retain(|dm| dm["id"] == "5000");
            dms.extend((0..400).map(|i| {
                json!({
                    "id": (30_000 + i).to_string(), "type": 1,
                    "recipients": [{"id": (20_000 + i).to_string(), "username": format!("person{i}")}],
                    "last_message_id": (40_000 + i).to_string(),
                })
            }));
        }
    }
    let mut h = Harness::with(recording);
    h.frames_until(connected);
    h.rt.frame(0.5);
    assert_eq!(h.state().client().unwrap().snapshot.channels.len(), 401);
    h
}

#[track_caller]
fn check_mounted_dms(h: &Harness) {
    let mounted =
        h.rt.elements()
            .iter()
            .filter(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("close-dm-"))
            })
            .count();
    assert!((1..=40).contains(&mounted), "{mounted} DMs mounted");
}

#[test]
fn a_long_dm_list_mounts_a_window_and_can_open_and_close_the_last_row() {
    let mut h = many_dms();
    check_mounted_dms(&h);
    assert!(h.rt.find("channel-5000").is_none());
    let heading = area(&h, "conversations-heading").unwrap();
    let first = area(&h, "channel-30399").unwrap();
    assert_eq!(first[1], heading[1] + heading[3] + 1.0);
    assert_eq!(first[3], 44.0);
    assert_eq!(area(&h, "channel-30398").unwrap()[1], first[1] + 45.0);

    let (x, y) = h.place("channel-30399");
    h.rt.pointer_move(x, y);
    h.rt.wheel(x, y, -45.0 * 200.0);
    h.frames_until(|rt| rt.find("channel-30199").is_some());
    h.rt.frame(0.5);
    check_mounted_dms(&h);
    assert!(h.rt.find("channel-30399").is_none());
    assert!(h.rt.find("channel-5000").is_none());

    h.change_with_tx(|_, tx| tx.scroll_center_in_instant("channels", "channel-5000"));
    h.frames_until(|rt| rt.find("channel-5000").is_some());
    h.rt.frame(0.5);
    check_mounted_dms(&h);
    assert!(h.rt.find("channel-30199").is_none());
    let [_, top, _, height] = area(&h, "channels").unwrap();
    let last = area(&h, "channel-5000").unwrap();
    assert!(last[1] >= top && last[1] + last[3] <= top + height);
    let close = |e: &rune::ElementInfo| e.key.as_deref() == Some("close-dm-5000");
    assert_eq!(in_dm(&h.rt, close)[0].opacity, 0.0);
    h.point_at("channel-5000");
    h.frames_until(|rt| in_dm(rt, close).iter().any(|e| e.opacity > 0.9));
    h.click("channel-5000");
    h.frames_until(|rt| rt.find("msg-5003").is_some());
    assert_eq!(
        h.state().client().unwrap().channel,
        Some(ChannelId::new(5000))
    );

    let path = "/channels/5000?silent=false";
    let deleted = json!({"id": "5000", "type": 1});
    servers::fake(h.state()).respond("DELETE", path, 200, deleted.clone());
    h.click("close-dm-5000");
    h.frames_until(|rt| !posted(rt, "DELETE", path).is_empty());
    assert_eq!(h.state().client().unwrap().channel, None);
    servers::fake(h.state()).dispatch("CHANNEL_DELETE", deleted);
    h.frames_until(|rt| rt.find("channel-5000").is_none());
    assert!(h.rt.find("channel-30000").is_some());
    check_mounted_dms(&h);
}

#[test]
fn a_new_message_moves_an_unmounted_dm_to_the_top_with_its_unread_badge() {
    let mut h = many_dms();
    let first = area(&h, "channel-30399").unwrap();
    assert!(h.rt.find("channel-5000").is_none());
    servers::fake(h.state()).dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "50000", "channel_id": "5000", "content": "hello", "timestamp": "",
            "author": {"id": "1001", "username": "ada", "global_name": "Ada"},
        }),
    );
    h.frames_until(|rt| {
        !in_dm(rt, |e| e.accessible_name.as_deref() == Some("1 mentions")).is_empty()
    });
    h.rt.frame(0.5);
    assert_eq!(area(&h, "channel-5000").unwrap(), first);
    assert_eq!(area(&h, "channel-30399").unwrap()[1], first[1] + 45.0);
    check_mounted_dms(&h);
    h.click("channel-5000");
    assert_eq!(
        h.state().client().unwrap().channel,
        Some(ChannelId::new(5000))
    );
}

fn dm_with_devices(devices: serde_json::Value, activities: serde_json::Value) -> Harness {
    let mut h = Harness::demo();
    h.frames_until(|rt| rt.find("friend-1001").is_some());
    h.change(|state| state.change_settings(|settings| settings.platform_indicators = true));
    let sent: ClientStatus = serde_json::from_value(devices.clone()).unwrap();
    let sent = [
        (Platform::Desktop, sent.desktop),
        (Platform::Mobile, sent.mobile),
        (Platform::Web, sent.web),
        (Platform::Console, sent.embedded),
    ];
    let game = activities[0]["name"]
        .as_str()
        .filter(|_| activities[0]["type"] == 0)
        .map(str::to_owned);
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "PRESENCE_UPDATE",
        json!({
            "user": {"id": "1001"}, "status": "online",
            "client_status": devices, "activities": activities,
        }),
    );
    h.frames_until(|rt| {
        let friends = &rt.state.client().unwrap().snapshot.friends;
        friends.iter().any(|friend| {
            let shown = sent
                .iter()
                .filter_map(|(platform, status)| Some((*platform, (*status)?)));
            friend.id == UserId::new(1001)
                && friend.platforms.iter().eq(shown)
                && friend.playing.first().map(|playing| &playing.name) == game.as_ref()
        })
    });
    h.rt.frame(0.5);
    h
}

fn in_dm(
    rt: &Runtime<State>,
    wanted: impl Fn(&rune::ElementInfo) -> bool,
) -> Vec<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains(DM) && wanted(e))
        .collect()
}

fn is_device(element: &rune::ElementInfo) -> bool {
    element.role == "img"
        && element.accessible_name.as_deref().is_some_and(|name| {
            ["Desktop: ", "Mobile: ", "Web: ", "Console: "]
                .iter()
                .any(|device| name.starts_with(device))
        })
}

fn dm_text(h: &Harness, wanted: &str) -> [f32; 4] {
    in_dm(&h.rt, |e| e.text.as_deref() == Some(wanted))
        .first()
        .unwrap()
        .visible
}

fn middle([_, y, _, height]: [f32; 4]) -> f32 {
    y + height / 2.0
}

#[track_caller]
fn devices_beside_name(h: &Harness) -> Vec<String> {
    let [row_x, _, row_width, _] = area(h, "channel-5000").unwrap();
    let [close, _, close_width, _] = area(h, "close-dm-5000").unwrap();
    assert!(close + close_width <= row_x + row_width);
    let name = dm_text(h, "Ada");
    assert!(name[2] >= 23.0, "the name is {} wide", name[2]);
    let mut right = name[0] + name[2];
    let mut labels = Vec::new();
    for device in in_dm(&h.rt, is_device) {
        let [x, _, width, _] = device.rect;
        assert!(
            (middle(device.rect) - middle(name)).abs() <= 1.0,
            "{:?} is not on the line of {name:?}",
            device.rect
        );
        assert!(x >= right && x + width <= close, "{:?}", device.rect);
        assert_eq!(device.visible, device.rect);
        right = x + width;
        labels.extend(device.accessible_name);
    }
    labels
}

#[test]
fn one_device_sits_beside_a_dm_name_without_adding_a_line() {
    let h = dm_with_devices(json!({"desktop": "dnd"}), json!([]));
    assert_eq!(devices_beside_name(&h), ["Desktop: Do Not Disturb"]);
    let row = area(&h, "channel-5000").unwrap();
    assert!((middle(dm_text(&h, "Ada")) - middle(row)).abs() <= 1.0);
}

#[test]
fn many_devices_share_the_dm_name_line_above_the_activity() {
    let mut h = dm_with_devices(
        json!({"desktop": "online", "mobile": "idle", "web": "dnd", "embedded": "online"}),
        json!([{"type": 0, "name": "Celeste"}]),
    );
    h.change(|state| state.change_settings(|settings| settings.sidebar_width = 320));
    h.rt.frame(0.5);
    assert_eq!(devices_beside_name(&h).len(), 4);
    check_indicators(&h.rt, DM);
    let name = dm_text(&h, "Ada");
    let activity = dm_text(&h, "Playing Celeste");
    assert!(activity[1] >= name[1] + name[3]);
    assert_eq!(activity[0], name[0]);
    dm_text(&h, "RUST");
}

#[track_caller]
fn check_game_line(rt: &Runtime<State>, row: &str, emoji: Option<&str>) {
    let elements: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains(row))
        .collect();
    let label = emoji.map_or_else(
        || "Playing Celeste".to_owned(),
        |emoji| format!("{emoji} Playing Celeste"),
    );
    let line = elements
        .iter()
        .find(|e| e.accessible_name.as_deref() == Some(label.as_str()))
        .unwrap_or_else(|| panic!("nothing in {row} is named {label}"));
    let inside: Vec<_> = elements
        .iter()
        .filter(|e| e.path != line.path && e.path.starts_with(&line.path))
        .collect();
    let words: Vec<_> = inside.iter().filter_map(|e| e.text.as_deref()).collect();
    assert_eq!(
        words,
        emoji.into_iter().chain(["Celeste"]).collect::<Vec<_>>()
    );
    let glyph = inside.iter().find(|e| e.role == "icon").unwrap();
    let name = inside
        .iter()
        .find(|e| e.text.as_deref() == Some("Celeste"))
        .unwrap();
    assert!(glyph.visible[2] >= 14.0, "{:?}", glyph.visible);
    assert_eq!(
        glyph.text_color,
        Some(crate::palette::Palette::dark().online)
    );
    assert!(glyph.rect[0] + glyph.rect[2] <= name.rect[0]);
    assert!((middle(glyph.rect) - middle(name.rect)).abs() <= 1.0);
    assert!(name.visible[2] > 0.0 && name.visible[3] == name.rect[3]);
}

#[test]
fn a_game_shows_a_controller_and_its_name_in_every_list() {
    let game = json!({"type": 0, "name": "Celeste"});
    let mut h = dm_with_devices(json!({"desktop": "idle"}), json!([game]));
    check_game_line(&h.rt, DM, None);
    check_game_line(&h.rt, "friend-1001/", None);
    let tree = h.rt.accessibility_tree();
    let read: Vec<_> = tree
        .nodes
        .iter()
        .filter_map(|(_, node)| node.label().or_else(|| node.value()))
        .collect();
    assert!(read.contains(&"Playing Celeste"), "{read:?}");
    assert!(!read.contains(&"Celeste"), "{read:?}");

    let leaf = json!({"type": 4, "name": "Custom Status", "emoji": {"name": "🍃"}});
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("member-1001").is_some());
    check_game_line(&h.rt, "member-1001/", None);
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "PRESENCE_UPDATE",
        json!({"user": {"id": "1001"}, "status": "online", "activities": [leaf, game]}),
    );
    h.frames_until(|rt| has_text(rt, "🍃 Playing Celeste"));
    h.rt.frame(0.5);
    check_game_line(&h.rt, "member-1001/", Some("🍃"));
}

#[test]
fn friends_show_the_activity_then_the_custom_status() {
    let h = dm_with_devices(
        json!({"desktop": "online"}),
        json!([
            {"type": 0, "name": "Celeste"},
            {"type": 4, "name": "Custom Status", "state": "chapter 3"},
        ]),
    );
    let elements = h.rt.elements();
    for (row, text, label) in [
        (
            "friend-1001/",
            "Celeste • chapter 3",
            "Playing Celeste • chapter 3",
        ),
        (
            "friend-1002/",
            "The Compilers • tea first",
            "Listening to The Compilers • tea first",
        ),
    ] {
        let line = elements
            .iter()
            .find(|e| {
                !e.exiting && e.path.contains(row) && e.accessible_name.as_deref() == Some(label)
            })
            .unwrap();
        assert!(elements.iter().any(|e| e.path.starts_with(&line.path)
            && e.text.as_deref() == Some(text)
            && !e.text_cut));
        assert!(
            elements
                .iter()
                .any(|e| e.path.starts_with(&line.path) && e.role == "icon")
        );
    }
    check_game_line(&h.rt, DM, None);
}

#[test]
fn a_custom_status_that_mentions_a_game_gets_no_controller() {
    let h = dm_with_devices(
        json!({"desktop": "idle"}),
        json!([{"type": 4, "name": "Custom Status", "state": "Playing Celeste"}]),
    );
    for row in [DM, "friend-1001/"] {
        let line = h.rt.elements().into_iter().find(|e| {
            !e.exiting && e.path.contains(row) && e.text.as_deref() == Some("Playing Celeste")
        });
        let line = line.unwrap();
        assert!(!h.rt.elements().iter().any(|e| {
            e.role == "icon" && e.path != line.path && e.path.starts_with(&line.path)
        }));
    }
}

#[test]
fn widening_the_dm_sidebar_never_trades_devices_for_a_tag() {
    let mut h = dm_with_devices(json!({"desktop": "online", "web": "idle"}), json!([]));
    for width in [219, 220, 230, 248] {
        h.change(|s| s.change_settings(|settings| settings.sidebar_width = width));
        h.rt.frame(0.5);
        assert_eq!(
            devices_beside_name(&h),
            ["Desktop: Online", "Web: Idle"],
            "at {width}"
        );
    }
    dm_text(&h, "RUST");
}

#[test]
fn devices_that_do_not_fit_beside_a_dm_name_are_counted() {
    let mut h = dm_with_devices(
        json!({"desktop": "online", "mobile": "idle", "web": "dnd", "embedded": "online"}),
        json!([]),
    );
    let rest = "Mobile: Idle, Web: Do Not Disturb, Console: Online";
    for width in [248, 180] {
        h.change(|state| state.change_settings(|settings| settings.sidebar_width = width));
        h.rt.frame(0.5);
        assert_eq!(devices_beside_name(&h), ["Desktop: Online", rest]);
        dm_text(&h, "+3");
    }
    check_indicators(&h.rt, "friend-1001/");
}

#[test]
fn an_active_dm_keeps_the_activity_and_phone_even_in_a_narrow_sidebar() {
    let mut h = dm_with_devices(
        json!({"desktop": "online", "mobile": "idle"}),
        json!([{"type": 0, "name": "Celeste"}]),
    );
    h.click("channel-5000");
    h.click("start-call");
    h.frames_until(|rt| {
        rt.find("stop-ringing-1001").is_some() && rt.state.call_screen.since.is_some()
    });
    h.change(|s| s.call_screen.since = Instant::now().checked_sub(Duration::from_hours(1)));
    for width in [crate::settings::SIDEBAR_WIDTH, 180] {
        h.change(|s| s.change_settings(|settings| settings.sidebar_width = width));
        h.rt.frame(0.5);
        let name = in_dm(&h.rt, |e| e.text.as_deref() == Some("Ada")).remove(0);
        assert!(!name.text_cut && name.visible[2] >= 23.0);
        assert!(in_dm(&h.rt, |e| e.key.as_deref() == Some("call-time")).is_empty());
        let game = dm_text(&h, "Celeste");
        let phone = in_dm(&h.rt, |e| e.accessible_name.as_deref() == Some("In call")).remove(0);
        assert!(game[1] >= name.visible[1] + name.visible[3]);
        assert!(game[2] > 0.0 && game[0] + game[2] <= phone.visible[0]);
        assert_eq!(phone.rect, phone.visible);
    }

    let next = h
        .state()
        .client()
        .unwrap()
        .session
        .cache()
        .channel(ChannelId::new(5000))
        .unwrap()
        .last_message_id
        .unwrap()
        .get()
        + 1;
    h.click("friends-entry");
    let fake = servers::fake(h.state());
    fake.dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": next.to_string(), "channel_id": "5000", "content": "hello", "timestamp": "",
            "author": {"id": "1001", "username": "ada", "global_name": "Ada"},
        }),
    );
    fake.dispatch(
        "TYPING_START",
        json!({"channel_id": "5000", "user_id": "1001", "timestamp": 1}),
    );
    let unread = |e: &rune::ElementInfo| e.accessible_name.as_deref() == Some("1 mentions");
    h.frames_until(|rt| {
        let rows = &rt.state.client().unwrap().snapshot.channels;
        rows.iter()
            .any(|row| row.id == ChannelId::new(5000) && row.typing)
            && !in_dm(rt, unread).is_empty()
    });
    h.rt.frame(0.5);
    let badge = in_dm(&h.rt, unread).remove(0);
    let phone = in_dm(&h.rt, |e| e.accessible_name.as_deref() == Some("In call")).remove(0);
    assert!(phone.visible[1] + phone.visible[3] <= badge.visible[1]);
    assert_eq!(badge.visible, badge.rect);
    let game = dm_text(&h, "Celeste");
    assert!(game[0] + game[2] <= badge.visible[0]);
    assert!(dm_text(&h, "Ada")[2] >= 23.0);
}

#[test]
fn an_active_dm_without_an_activity_shows_in_call() {
    let mut h = dm_with_devices(json!({}), json!([]));
    h.click("channel-5000");
    h.click("start-call");
    h.frames_until(|rt| !in_dm(rt, |e| e.text.as_deref() == Some("In call")).is_empty());
    assert!(dm_text(&h, "In call")[1] > dm_text(&h, "Ada")[1]);
    assert!(in_dm(&h.rt, |e| e.key.as_deref() == Some("call-time")).is_empty());
}

#[test]
fn call_and_unread_marks_beside_a_dm_push_out_devices_before_the_name() {
    let mut h = dm_with_devices(json!({"desktop": "dnd", "mobile": "idle"}), json!([]));
    h.state()
        .backend
        .replay
        .as_ref()
        .unwrap()
        .call_from("1001", "5000");
    let calling = |e: &rune::ElementInfo| e.accessible_name.as_deref() == Some("Calling you");
    let unread = |e: &rune::ElementInfo| e.accessible_name.as_deref() == Some("1 mentions");
    h.frames_until(|rt| !in_dm(rt, calling).is_empty() && !in_dm(rt, unread).is_empty());
    for (width, devices) in [
        (180, &[][..]),
        (200, &["Desktop: Do Not Disturb, Mobile: Idle"][..]),
        (320, &["Desktop: Do Not Disturb", "Mobile: Idle"][..]),
    ] {
        h.change(|state| state.change_settings(|settings| settings.sidebar_width = width));
        h.rt.frame(0.5);
        assert_eq!(devices_beside_name(&h), devices, "at {width}");
        let [close, ..] = area(&h, "close-dm-5000").unwrap();
        let call = in_dm(&h.rt, calling).remove(0).rect;
        let unread = in_dm(&h.rt, unread).remove(0).rect;
        for device in in_dm(&h.rt, is_device) {
            assert!(device.rect[0] + device.rect[2] <= call[0]);
        }
        assert!(call[0] + call[2] <= unread[0]);
        assert!(unread[0] + unread[2] <= close);
    }
}

#[test]
fn a_server_owners_name_and_tag_fit_with_four_devices() {
    let mut h = in_general();
    h.frames_until(|rt| rt.find("member-1000").is_some());
    h.change(|state| state.change_settings(|settings| settings.platform_indicators = true));
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "GUILD_MEMBER_LIST_UPDATE",
        json!({
            "guild_id":"2000", "id":"everyone",
            "ops":[{"op":"SYNC","range":[0,99],"items":[
                {"group":{"id":"online", "count":1}},
                {"member":{"user":{"id":"1000","username":"owner","primary_guild":{
                    "identity_guild_id":"2000","identity_enabled":true,"tag":"RUST","badge":"00"
                }}, "roles":[], "presence":{"status":"online","client_status":{
                    "desktop":"online","mobile":"idle","web":"dnd","embedded":"online"
                }}}}
            ]}]
        }),
    );
    h.frames_until(|rt| indicator(rt, "member-1000/", "Console: Online").is_some());
    h.rt.frame(0.5);
    check_indicators(&h.rt, "member-1000/");
    for label in ["owner", "RUST"] {
        let item = h
            .rt
            .elements()
            .into_iter()
            .find(|e| {
                !e.exiting && e.path.contains("member-1000/") && e.text.as_deref() == Some(label)
            })
            .unwrap();
        assert!(
            item.visible[2] >= 28.0,
            "{label} has width {}",
            item.visible[2]
        );
    }
}

#[test]
fn device_only_updates_do_not_show_an_offline_dot() {
    let mut h = in_general();
    h.change(|s| s.change_settings(|settings| settings.platform_indicators = true));
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "PRESENCE_UPDATE",
        json!({"user":{"id":"1003"}, "client_status":{"desktop":"online","web":"dnd"}}),
    );
    h.frames_until(|rt| indicator(rt, "member-1003/", "Web: Do Not Disturb").is_some());
    assert!(indicator(&h.rt, "member-1003/", "Desktop: Online").is_some());
    assert!(indicator(&h.rt, "member-1003/", "Offline").is_none());
}

fn with_app_dm() -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let replay = h.state().backend.replay.as_ref().unwrap();
    replay.dispatch(
        "CHANNEL_CREATE",
        json!({
            "id":"5210", "type":1, "last_message_id":"6100",
            "recipients":[{"id":"1300","username":"Helper","bot":true}]
        }),
    );
    replay.dispatch(
        "PRESENCE_UPDATE",
        json!({
            "user":{"id":"1001"}, "status":"dnd", "client_status":{"desktop":"dnd"}, "activities":[]
        }),
    );
    h.frames_until(|rt| {
        rt.find("channel-5210").is_some()
            && indicator(rt, "friend-1001/", "Do Not Disturb").is_some()
    });
    h.rt.frame(0.5);
    h
}

#[test]
fn the_app_badge_sits_beside_a_direct_message_name() {
    let mut h = with_app_dm();
    for width in [248, 180] {
        h.change(|s| s.change_settings(|settings| settings.sidebar_width = width));
        h.rt.frame(0.5);
        let elements = h.rt.elements();
        let text = |value: &str| {
            elements
                .iter()
                .find(|e| {
                    !e.exiting
                        && e.path.contains("channel-5210/")
                        && e.text.as_deref() == Some(value)
                })
                .unwrap()
        };
        let name = text("Helper");
        let badge = text("APP");
        let close = area(&h, "close-dm-5210").unwrap();
        assert!(!badge.text_cut && badge.visible[2] == badge.rect[2]);
        assert!(name.visible[2] >= 24.0 && name.rect[0] + name.rect[2] <= badge.rect[0]);
        assert!(badge.rect[0] + badge.rect[2] < close[0]);
        assert!((middle(name.rect) - middle(badge.rect)).abs() <= 1.0);
    }
    assert!(in_dm(&h.rt, |e| e.text.as_deref() == Some("APP")).is_empty());
    h.click("channel-5210");
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.rt.frame(0.5);
    assert!(h.rt.elements().iter().any(|e| !e.exiting
        && e.path.contains("header-person/")
        && e.text.as_deref() == Some("APP")
        && !e.text_cut
        && e.visible[2] >= e.rect[2] - 0.5));
}

#[test]
fn a_friends_name_device_and_tag_center_when_their_activity_ends() {
    let mut h = dm_with_devices(
        json!({"desktop": "dnd"}),
        json!([{"type": 0, "name": "Celeste"}]),
    );
    let heading = |rt: &Runtime<State>| {
        let name = rt
            .elements()
            .into_iter()
            .find(|e| {
                !e.exiting && e.path.contains("friend-1001/") && e.text.as_deref() == Some("Ada")
            })
            .unwrap();
        let desktop = indicator(rt, "friend-1001/", "Desktop: Do Not Disturb").unwrap();
        let tag = indicator(rt, "friend-1001/", "Server tag RUST").unwrap();
        [name.rect, desktop.rect, tag.rect]
    };
    check_game_line(&h.rt, "friend-1001/", None);
    let center = middle(area(&h, "friend-1001").unwrap());
    for rect in heading(&h.rt) {
        assert!(middle(rect) < center);
    }
    servers::fake(h.state()).dispatch(
        "PRESENCE_UPDATE",
        json!({"user": {"id": "1001"}, "status": "online", "client_status": {"desktop": "dnd"}, "activities": []}),
    );
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .snapshot
            .friends
            .iter()
            .any(|friend| friend.id == UserId::new(1001) && friend.activity.is_none())
    });
    h.rt.frame(0.5);
    for rect in heading(&h.rt) {
        assert!((middle(rect) - center).abs() <= 1.0, "{rect:?}");
    }
}

#[test]
fn friends_without_activity_show_presence_only_on_the_avatar() {
    let h = with_app_dm();
    assert!(indicator(&h.rt, "friend-1001/", "Do Not Disturb").is_some());
    assert!(!h.rt.elements().iter().any(|e| {
        !e.exiting && e.path.contains("friend-1001/") && e.text.as_deref() == Some("Do Not Disturb")
    }));
}
