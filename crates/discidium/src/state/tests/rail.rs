use super::*;
use crate::snapshot::RailItem;

#[test]
fn typing_in_the_switcher_reuses_the_rail_but_a_new_icon_replaces_initials() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let initials = |rt: &Runtime<State>| {
        rt.elements().iter().any(|e| {
            !e.exiting && e.path.contains("/guild-2000/") && e.text.as_deref() == Some("RC")
        })
    };
    let icon = h
        .state()
        .client()
        .unwrap()
        .snapshot
        .rail
        .iter()
        .find_map(|item| match item {
            RailItem::Guild(guild) if guild.id == GuildId::new(2000) => guild.icon.clone(),
            RailItem::Guild(_) | RailItem::Folder(_) => None,
        })
        .unwrap();
    h.change(State::toggle_switcher);
    h.rt.frame(0.5);
    assert!(initials(&h.rt));
    let before = h.rt.stats.commits;
    h.press(Key::Text("a".into()), Mods::NONE);
    assert_eq!(
        h.state()
            .client()
            .unwrap()
            .switcher
            .as_ref()
            .unwrap()
            .query
            .text,
        "a"
    );
    assert!(h.rt.stats.commits > before);
    assert!(h.rt.frame_cache_counts().memo_hits > 0);
    assert!(
        !h.rt
            .frame_damage()
            .rebuilt
            .iter()
            .any(|path| path.contains("/slot-guild-"))
    );
    h.change(|s| {
        s.images.loaded(
            icon.clone(),
            b"<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'/>".to_vec(),
        );
        s.images.get(&icon).unwrap().wait().unwrap();
    });
    h.rt.frame(0.0);
    assert!(h.rt.find("guild-2000").is_some());
    assert!(!initials(&h.rt));
}

fn add_servers(h: &mut Harness, count: u64) {
    for id in 0..count {
        h.state().backend.replay.as_ref().unwrap().dispatch(
            "GUILD_CREATE",
            json!({
                "id": (9000 + id).to_string(), "name": format!("Server {id}"),
                "channels": [{"id": (10000 + id).to_string(), "name": "chat", "type": 0}],
                "roles": [], "members": [],
            }),
        );
    }
    let last = format!("guild-{}", 9000 + count - 1);
    h.frames_until(|rt| rt.find(&last).is_some());
    h.rt.frame(0.5);
}

fn drag_to(h: &mut Harness, source: &str, y: f32) -> f32 {
    let (x, start) = h.point_at(source);
    h.rt.pointer_down(x, start);
    for step in 1..=8_u8 {
        h.rt.pointer_move(x, start + (y - start) * f32::from(step) / 8.0);
        h.rt.frame(1.0 / 60.0);
    }
    x
}

fn drop_server(h: &mut Harness, source: &str, y: f32, marker: &str) {
    let x = drag_to(h, source, y);
    assert!(h.rt.find(marker).is_some(), "no {marker} at {y}");
    h.rt.pointer_up(x, y);
    h.rt.frame(0.0);
    assert!(h.rt.find(marker).is_none());
}

#[track_caller]
fn check_order(h: &mut Harness, top: &[u64], inside: &[u64]) {
    h.rt.frame(0.5);
    let client = h.state().client().unwrap();
    assert_eq!(client.place, Place::Home);
    let rail = &client.snapshot.rail;
    let [servers @ .., RailItem::Folder(folder)] = rail.as_slice() else {
        panic!("expected a folder at the end of the rail: {rail:?}");
    };
    assert_eq!(folder.id, 42);
    let members: Vec<_> = folder.guilds.iter().map(|g| g.id.get()).collect();
    assert_eq!(members, inside);
    assert_eq!(servers.len(), top.len());
    for (item, id) in servers.iter().zip(top) {
        assert!(
            matches!(item, RailItem::Guild(g) if g.id.get() == *id),
            "expected guild {id}, got {item:?}"
        );
    }
}

#[test]
fn dragging_to_either_edge_or_the_gap_moves_a_server_without_opening_it() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    add_servers(&mut h, 2);

    let [_, top, _, height] = area(&h, "guild-9001").unwrap();
    drop_server(&mut h, "guild-2000", top + 0.1 * height, "rail-insert");
    check_order(&mut h, &[2000, 9001, 9000], &[4000, 6000]);

    let [_, top, _, height] = area(&h, "guild-9000").unwrap();
    drop_server(&mut h, "guild-2000", top + 0.9 * height, "rail-insert");
    check_order(&mut h, &[9001, 9000, 2000], &[4000, 6000]);

    let [_, top, _, height] = area(&h, "guild-9001").unwrap();
    let [_, next, ..] = area(&h, "guild-9000").unwrap();
    assert!(top + height < next);
    drop_server(
        &mut h,
        "guild-2000",
        (top + height + next) / 2.0,
        "rail-insert",
    );
    check_order(&mut h, &[9001, 2000, 9000], &[4000, 6000]);

    h.click("guild-2000");
    h.frames_until(|rt| rt.find("channel-2101").is_some());
}

#[test]
fn escape_cancels_the_drop_even_when_released_over_a_valid_target() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    add_servers(&mut h, 1);
    let [_, top, _, height] = area(&h, "guild-9000").unwrap();
    let y = top + 0.1 * height;
    let x = drag_to(&mut h, "guild-2000", y);
    assert!(h.rt.find("rail-insert").is_some());
    h.press(Key::Escape, Mods::NONE);
    assert!(h.rt.find("rail-insert").is_none());
    h.rt.pointer_up(x, y);
    check_order(&mut h, &[9000, 2000], &[4000, 6000]);
    assert!(posted(&h.rt, "PATCH", "/users/@me/settings-proto/1").is_empty());
}

#[test]
fn dragging_a_server_into_a_folder_then_reordering_and_moving_it_out() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    add_servers(&mut h, 1);
    let (_, middle) = h.place("folder-42");
    drop_server(&mut h, "guild-2000", middle, "rail-into");
    check_order(&mut h, &[9000], &[4000, 6000, 2000]);

    assert!(h.rt.find("guild-2000").is_none());
    h.click("folder-42");
    h.frames_until(|rt| rt.find("guild-2000").is_some());
    let [_, top, _, height] = area(&h, "guild-4000").unwrap();
    drop_server(&mut h, "guild-2000", top + 0.1 * height, "rail-insert");
    check_order(&mut h, &[9000], &[2000, 4000, 6000]);

    let [_, top, _, height] = area(&h, "guild-9000").unwrap();
    drop_server(&mut h, "guild-2000", top + 0.1 * height, "rail-insert");
    check_order(&mut h, &[2000, 9000], &[4000, 6000]);
}

#[test]
fn holding_a_drag_at_the_bottom_scrolls_to_servers_below_the_viewport() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    add_servers(&mut h, 30);
    let [_, top, _, height] = area(&h, "rail-scroll").unwrap();
    let bottom = top + height;
    assert!(h.place("guild-9015").1 > bottom);
    let x = drag_to(&mut h, "guild-9029", bottom - 6.0);
    h.frames_until(|rt| rt.find("guild-9015").unwrap().1 < bottom - 100.0);
    let [_, top, _, height] = area(&h, "guild-9015").unwrap();
    let y = top + 0.1 * height;
    h.rt.pointer_move(x, y);
    h.rt.frame(1.0 / 60.0);
    h.rt.pointer_up(x, y);
    let order: Vec<_> = (9016..9029)
        .rev()
        .chain([9029])
        .chain((9000..=9015).rev())
        .chain([2000])
        .collect();
    check_order(&mut h, &order, &[4000, 6000]);
}

#[test]
fn unread_servers_out_of_view_can_be_reached() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let unread = "guild-2000";
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "3100", "channel_id": "2102", "content": "help <@1000>", "timestamp": "",
            "author": {"id": "1001", "username": "ada"},
            "mentions": [{"id": "1000", "username": "you"}],
        }),
    );
    assert!(h.rt.find("new-below").is_none());
    add_servers(&mut h, 30);
    h.frames_until(|rt| rt.find("new-below").is_some());
    assert!(h.rt.find("new-above").is_none());
    h.click("new-below");
    h.frames_until(|rt| rt.find("new-below").is_none());
    let (_, y) = h.rt.find(unread).unwrap();
    assert!((0.0..760.0).contains(&y), "{unread} is at {y}");
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "11000", "channel_id": "10029", "guild_id": "9029",
            "content": "hello <@1000>", "timestamp": "",
            "author": {"id": "1001", "username": "ada"},
            "mentions": [{"id": "1000", "username": "you"}],
        }),
    );
    h.frames_until(|rt| rt.find("new-above").is_some());
    h.click("new-above");
    h.frames_until(|rt| rt.find("new-above").is_none() && rt.find("new-below").is_some());
    let (_, y) = h.rt.find("guild-9029").unwrap();
    assert!((0.0..760.0).contains(&y), "guild-9029 is at {y}");
}

#[test]
fn side_scroll_bars_end_above_the_bottom_panel() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let channels: Vec<_> = (0..40)
        .map(|index| json!({"id": (20_000 + index).to_string(), "type": 0, "name": "many"}))
        .collect();
    for id in 9000..9030 {
        h.state().backend.replay.as_ref().unwrap().dispatch(
            "GUILD_CREATE",
            json!({
                "id": id.to_string(), "name": "Server",
                "channels": if id == 9000 { &channels[..] } else { &[] },
                "roles": [], "members": [],
            }),
        );
    }
    h.frames_until(|rt| rt.find("guild-9029").is_some());
    h.change(|state| state.select_guild(GuildId::new(9000)));
    h.frames_until(|rt| rt.find("channel-20039").is_some());
    h.rt.frame(0.5);
    let [_, panel, ..] = area(&h, "user-panel").unwrap();
    for list in ["channels", "rail-scroll"] {
        let track = format!("/{list}-scroll-area/scroll-bar");
        let elements = h.rt.elements();
        let bar = elements
            .iter()
            .find(|element| element.path.ends_with(&track));
        let [_, top, _, height] = bar.unwrap().rect;
        assert!(height > 0.0, "{list} has no scroll bar");
        assert!(
            top + height <= panel,
            "the {list} scroll bar ends at {} and the panel starts at {panel}",
            top + height
        );
    }
}
