use super::*;

#[test]
fn unread_servers_out_of_view_can_be_reached() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let unread = "guild-2000";
    h.rt.state.backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "3100", "channel_id": "2102", "content": "help <@1000>", "timestamp": "",
            "author": {"id": "1001", "username": "ada"},
            "mentions": [{"id": "1000", "username": "you"}],
        }),
    );
    assert!(h.rt.find("new-below").is_none());
    for id in 0..30 {
        h.rt.state.backend.replay.as_ref().unwrap().dispatch(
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
