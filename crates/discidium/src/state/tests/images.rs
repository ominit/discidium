use super::*;
use crate::markdown::Emoji;

fn height(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap()
        .rect[3]
}

#[test]
fn emoji_replace_their_names_once_downloaded() {
    let mut h = in_general();
    let emoji = |id: u64| {
        let name = "a_name_so_long_that_it_must_wrap";
        format!("<:{name}:{id}>").repeat(12)
    };
    h.rt.state.backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "3160", "channel_id": "2101", "type": 0, "timestamp": "",
            "content": format!("look {}", emoji(1)),
            "author": {"id": "1001", "username": "ada"},
            "embeds": [{
                "description": emoji(2),
                "fields": [{"name": "Field", "value": emoji(3)}],
            }],
            "components": [{"type": 17, "components": [{"type": 10, "content": emoji(4)}]}],
        }),
    );
    h.frames_until(|rt| rt.find("msg-3160").is_some());
    h.rt.frame(0.5);
    for id in 1..=4 {
        let named = height(&h.rt, "msg-3160");
        h.rt.state
            .inbox_tx
            .send(Inbox::Avatar {
                url: Emoji::url_for(id, false),
                bytes: Vec::new(),
            })
            .unwrap();
        h.rt.frame(0.5);
        h.rt.frame(0.5);
        let pictured = height(&h.rt, "msg-3160");
        assert!(
            pictured < named,
            "emoji {id}: {pictured} is not under {named}"
        );
    }
}

#[test]
fn long_links_stay_inside_the_chat() {
    let mut h = in_general();
    let mut send = |id: &str, content: String| {
        h.rt.state.backend.replay.as_ref().unwrap().dispatch(
            "MESSAGE_CREATE",
            json!({
                "id": id, "channel_id": "2101", "type": 0, "timestamp": "", "content": content,
                "author": {"id": "1001", "username": "ada"},
            }),
        );
        let key = format!("msg-{id}");
        h.frames_until(|rt| rt.find(&key).is_some());
        h.rt.frame(0.5);
        height(&h.rt, &key)
    };
    send("3170", "first".to_owned());
    let short = send("3171", "https://example.com/a".to_owned());
    let long = send("3172", format!("https://example.com/{}", "a".repeat(400)));
    assert!(long > short * 2.0, "{long} against {short}");
}
