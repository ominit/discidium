use super::*;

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
                "channels": [], "roles": [], "members": [],
            }),
        );
    }
    h.frames_until(|rt| rt.find("new-below").is_some());
    assert!(h.rt.find("new-above").is_none());
    h.click("new-below");
    h.frames_until(|rt| rt.find("new-below").is_none());
    let (_, y) = h.rt.find(unread).unwrap();
    assert!((0.0..760.0).contains(&y), "{unread} is at {y}");
    let (x, y) = h.rt.find("rail").unwrap();
    h.rt.wheel(x, y, 5000.0);
    h.frames_until(|rt| rt.find("new-below").is_some());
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
