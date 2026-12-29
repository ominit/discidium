use super::*;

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
        ("Web: Do not disturb", p.dnd),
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
    h.frames_until(|rt| indicator(rt, rows[0], "Web: Do not disturb").is_some());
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
        assert!(indicator(&h.rt, row, "Web: Do not disturb").is_none());
    }
    h.change(|state| state.change_settings(|settings| settings.platform_indicators = false));
    h.rt.frame(0.5);
    for row in rows {
        assert!(indicator(&h.rt, row, "Web: Idle").is_none());
        assert!(indicator(&h.rt, row, "Desktop: Online").is_none());
    }
}

#[test]
fn platform_indicators_fit_in_the_narrowest_dm_sidebar() {
    let mut h = Harness::demo();
    h.frames_until(|rt| rt.find("friend-1001").is_some());
    h.change(|state| {
        state.change_settings(|settings| {
            settings.platform_indicators = true;
            settings.sidebar_width = 180;
        })
    });
    update_platforms(&h, "dnd");
    h.frames_until(|rt| indicator(rt, "channel-5000/", "Console: Online").is_some());
    h.rt.frame(0.5);
    let [close, ..] = area(&h, "close-dm-5000").unwrap();
    assert!(check_indicators(&h.rt, "channel-5000/") <= close);
    let name =
        h.rt.elements()
            .into_iter()
            .find(|e| {
                !e.exiting && e.path.contains("channel-5000/") && e.text.as_deref() == Some("Ada")
            })
            .unwrap();
    assert!(name.visible[2] >= 24.0);
    check_indicators(&h.rt, "friend-1001/");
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
    h.frames_until(|rt| indicator(rt, "member-1003/", "Web: Do not disturb").is_some());
    assert!(indicator(&h.rt, "member-1003/", "Desktop: Online").is_some());
    assert!(indicator(&h.rt, "member-1003/", "Offline").is_none());
}
