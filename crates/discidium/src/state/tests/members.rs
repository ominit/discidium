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
