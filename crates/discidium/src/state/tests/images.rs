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
    h.state().backend.replay.as_ref().unwrap().dispatch(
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
        h.state()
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
        h.state().backend.replay.as_ref().unwrap().dispatch(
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

#[test]
fn a_gif_moves_opens_large_and_can_show_its_link() {
    let mut h = in_general();
    let link = "https://example.com/gifs/cat";
    let media = |ending: &str, side: u32| {
        let url = format!("https://example.invalid/cat.{ending}");
        json!({"url": url, "proxy_url": url, "width": side, "height": side})
    };
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "3180", "channel_id": "2101", "type": 0, "timestamp": "", "content": link,
            "author": {"id": "1001", "username": "ada"},
            "embeds": [{
                "type": "gifv", "url": link, "title": "Cat", "provider": {"name": "Klipy"},
                "thumbnail": media("webp", 480), "video": media("mp4", 480),
            }],
        }),
    );
    h.frames_until(|rt| rt.find("picture-3180-0").is_some());
    let shows_link = |h: &Harness| h.texts().iter().any(|text| text == link);
    assert!(!shows_link(&h));
    h.change(|state| state.change_settings(|settings| settings.media_links = true));
    h.rt.frame(0.5);
    assert!(shows_link(&h));

    h.click("picture-3180-0");
    h.frames_until(|rt| rt.find("lightbox").is_some());
    let open = h.state().client().unwrap().lightbox.clone().unwrap();
    assert_eq!((open.image.width, open.image.height), (480, 480));
    assert_eq!(
        open.preview.as_deref(),
        Some("https://example.invalid/cat.webp?animated=true&width=600&height=600")
    );
    assert!(open.image.url.contains("animated=true"), "{:?}", open.image);
    assert_eq!(open.original.as_deref(), Some(link));
}

#[test]
fn game_icon_loads_on_view_and_is_reused_across_cards() {
    use discidium_core::model::UserId;

    let mut h = Harness::with_pictures();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let fake = h.state().backend.replay.as_ref().unwrap();
    let path = "/applications/42/rpc";
    let hash = "abcde0123456789fabcde0123456789f";
    fake.respond("GET", path, 200, json!({"id":"42", "icon":hash}));
    let game = json!({"name":"Stack", "type":0, "application_id":"42"});
    fake.dispatch(
        "PRESENCE_UPDATE",
        json!({
            "user":{"id":"1001"}, "guild_id":"2000", "status":"online", "activities":[game]
        }),
    );
    let user = UserId::new(1001);
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .presence(user)
            .is_some_and(|presence| presence.activities.contains(&game))
    });
    assert!(posted(&h.rt, "GET", path).is_empty());

    h.change(|s| s.open_profile(user, Spot::default().into()));
    h.frames_until(|rt| rt.find("game-art-42").is_some());
    assert_eq!(height(&h.rt, "game-art-42"), 60.0);
    h.frames_until(|rt| rt.state.images.game_icon(Id::new(42)).is_some());
    let url = format!("https://cdn.discordapp.com/app-icons/42/{hash}.png?size=128");
    assert!(h.state().images.is_loaded(&url));
    h.state().images.get(&url).unwrap().wait().unwrap();
    assert_eq!(height(&h.rt, "game-art-42"), 60.0);
    h.change(State::close_profile);
    h.rt.frame(0.5);
    h.click("home");
    h.frames_until(|rt| rt.find("active-1001").is_some());
    assert_eq!(height(&h.rt, "game-art-42"), 32.0);
    let requests = h.state().backend.replay.as_ref().unwrap().requests();
    let lookups: Vec<_> = requests.iter().filter(|r| r.path == path).collect();
    assert_eq!(lookups.len(), 1);
    assert!(lookups[0].authorization.is_none());
}

#[test]
fn game_icon_replaces_only_missing_or_broken_activity_pictures() {
    let mut h = Harness::with_pictures();
    h.frames_until(connected);
    h.frames_until(|rt| rt.find("active-1001").is_some());
    for (app, bytes) in [
        (
            81,
            Some(b"<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'/>".to_vec()),
        ),
        (82, None),
        (83, Some(b"not a picture".to_vec())),
    ] {
        let url = format!("https://cdn.discordapp.com/app-assets/{app}/42.png");
        h.change(|s| s.images.expect(&url, 64.0));
        let path = format!("/applications/{app}/rpc");
        let fake = h.state().backend.replay.as_ref().unwrap();
        fake.respond(
            "GET",
            &path,
            200,
            json!({"id":app, "icon":"0123456789abcdef0123456789abcdef"}),
        );
        fake.dispatch(
            "PRESENCE_UPDATE",
            json!({
                "user":{"id":"1001"}, "status":"online", "activities":[{
                    "name":"Stack", "type":0, "application_id":app, "assets":{"large_image":"42"}
                }]
            }),
        );
        let key = format!("activity-cover-{url}");
        h.frames_until(|rt| rt.find(&key).is_some());
        assert!(posted(&h.rt, "GET", &path).is_empty());
        h.state()
            .inbox_tx
            .send(Inbox::Artwork {
                url: url.clone(),
                bytes,
            })
            .unwrap();
        if app == 81 {
            h.frames_until(|rt| {
                rt.state
                    .images
                    .get(&url)
                    .is_some_and(rune::image::Image::is_ready)
            });
            h.rt.frame(0.5);
            assert!(h.rt.find(&key).is_some());
            assert!(posted(&h.rt, "GET", &path).is_empty());
        } else {
            h.frames_until(|rt| rt.state.images.game_icon(Id::new(app)).is_some());
            assert_eq!(posted(&h.rt, "GET", &path).len(), 1);
            assert!(h.rt.find(&format!("game-art-{app}")).is_some());
        }
    }
}
