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
    for id in 0..30 {
        h.state().backend.replay.as_ref().unwrap().dispatch(
            "GUILD_CREATE",
            json!({
                "id": (9000 + id).to_string(), "name": format!("Server {id}"),
                "channels": [{"id": (10000 + id).to_string(), "name": "chat", "type": 0}],
                "roles": [], "members": [],
            }),
        );
    }
    h.frames_until(|rt| rt.find("guild-9029").is_some() && rt.find("new-below").is_some());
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
