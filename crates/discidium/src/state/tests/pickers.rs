use discidium_core::model::UserId;

use super::*;

const MESSAGES: &str = "/channels/2101/messages";

fn sent(h: &mut Harness) -> serde_json::Value {
    h.frames_until(|rt| !posted(rt, "POST", MESSAGES).is_empty());
    posted(&h.rt, "POST", MESSAGES).remove(0)
}

#[test]
fn picking_a_gif_or_sticker_while_disconnected_keeps_the_reply() {
    for (tab, item) in [
        ("picker-gifs", "gif-0"),
        ("picker-stickers", "sticker-7101"),
    ] {
        let mut h = in_general();
        h.change(|state| state.reply_to(MessageId::new(3005)));
        let client = h.state().client().unwrap();
        let session = client.session.id();
        let reply = client.draft.clone();
        assert!(matches!(reply, Draft::Reply { .. }));
        h.click("emoji-button");
        h.click(tab);
        if tab == "picker-gifs" {
            h.frames_until(|rt| rt.find("gif-trending").is_some());
            h.click("gif-trending");
        }
        h.frames_until(|rt| rt.find(item).is_some());
        h.change(|state| {
            state.receive(Inbox::Client {
                session,
                event: ClientEvent::Connection(ConnectionState::Reconnecting {
                    reason: "disconnected".to_owned(),
                }),
            });
        });
        h.click(item);
        let client = h.state().client().unwrap();
        assert_eq!(client.draft, reply);
        assert!(client.emoji.is_some());
        assert!(
            client
                .notice
                .as_deref()
                .is_some_and(|notice| notice.contains("offline"))
        );
        assert!(posted(&h.rt, "POST", MESSAGES).is_empty());
        assert!(posted(&h.rt, "POST", "/gifs/select").is_empty());
    }
}

#[test]
fn picking_a_gif_sends_its_link_and_tells_discord() {
    let mut h = in_general();
    h.change(|state| state.composer_field().insert("half a thought"));
    h.click("emoji-button");
    h.click("picker-gifs");
    h.frames_until(|rt| rt.find("gif-category-0").is_some());
    h.click("gif-category-0");
    h.frames_until(|rt| rt.find("gif-0").is_some());
    let requests = h.state().backend.replay.as_ref().unwrap().requests();
    assert!(requests.iter().any(|request| {
        request
            .path
            .starts_with("/gifs/search?q=cats&media_format=webm")
    }));
    h.click("gif-0");
    assert_eq!(sent(&mut h)["content"], "https://example.com/gifs/1");
    h.frames_until(|rt| !posted(rt, "POST", "/gifs/select").is_empty());
    let picked = posted(&h.rt, "POST", "/gifs/select").remove(0);
    assert_eq!(picked, json!({"id": "1", "q": "cats"}));
    assert_eq!(h.state().client().unwrap().composer.text, "half a thought");
    assert!(h.rt.find("emoji-panel").is_none());
}

#[test]
fn typing_searches_for_gifs() {
    let mut h = in_general();
    h.click("emoji-button");
    h.click("picker-gifs");
    h.frames_until(|rt| rt.find("gif-category-0").is_some());
    h.change(|state| state.emoji_field().insert("crab"));
    h.frames_until(|rt| rt.find("gif-0").is_some());
    let searches = h
        .state()
        .backend
        .replay
        .as_ref()
        .unwrap()
        .requests()
        .iter()
        .filter(|request| request.path.starts_with("/gifs/search"))
        .count();
    assert_eq!(searches, 1);
}

#[test]
fn stickers_send_right_away() {
    let mut h = in_general();
    h.click("emoji-button");
    h.click("picker-stickers");
    h.click("sticker-7101");
    let message = sent(&mut h);
    assert_eq!(message["sticker_ids"], json!(["7101"]));
    assert_eq!(message["content"], "");
}

#[test]
fn one_button_opens_the_tab_used_last() {
    let mut h = in_general();
    h.click("emoji-button");
    assert!(h.rt.find("emoji-search").is_some());
    h.click("picker-stickers");
    assert!(h.rt.find("sticker-7101").is_some());
    h.click("emoji-button");
    assert!(h.rt.find("emoji-panel").is_none());
    h.click("emoji-button");
    assert!(h.rt.find("sticker-7101").is_some());

    h.change(|state| state.close_emoji());
    h.change(|state| state.react_with_any(MessageId::new(3005)));
    h.rt.frame(0.0);
    assert!(h.rt.find("emoji-search").is_some());
    assert!(h.rt.find("picker-stickers").is_none());
}

fn frequent(h: &Harness) -> Vec<String> {
    let panel = h.state().client().unwrap().emoji.as_ref().unwrap();
    let first = panel.emoji.sections.first().unwrap();
    if first.id != crate::emoji::FREQUENT {
        return Vec::new();
    }
    first.items.iter().map(|item| item.tag.clone()).collect()
}

fn say(h: &mut Harness, text: &str) {
    h.change(|state| state.composer_field().insert(text));
    h.change(State::send);
}

#[test]
fn emoji_you_send_and_react_with_are_counted_apart() {
    let mut h = in_general();
    say(&mut h, "🔥 and 🔥 <:ferris:7002>");
    say(&mut h, "<:ferris:7002>");
    h.click("emoji-button");
    h.frames_until(|rt| !posted(rt, "GET", "/users/@me/settings-proto/2").is_empty());
    h.frames_until(|rt| rt.find("fold-frequent").is_some());
    assert_eq!(frequent(&h), ["<:ferris:7002>", "🔥"]);

    h.change(|state| state.close_emoji());
    h.change(|state| state.react_with_any(MessageId::new(3005)));
    assert!(frequent(&h).is_empty());
    h.change(|state| state.pick_emoji(Some("🎉".to_owned())));
    h.change(|state| state.react_with_any(MessageId::new(3005)));
    assert_eq!(frequent(&h), ["🎉"]);
    h.frames_until(|rt| {
        let client = rt.state.client().unwrap();
        let channel = client.snapshot.channel.as_ref().unwrap();
        channel.reaction_choices.first().unwrap().label == "🎉"
    });
    let choices = &h.state().client().unwrap().snapshot;
    assert_eq!(choices.channel.as_ref().unwrap().reaction_choices.len(), 4);
}

#[test]
fn sections_fold_and_stay_folded() {
    let mut h = in_general();
    h.click("emoji-button");
    assert!(h.rt.find("emoji-<:ferris:7002>").is_some());
    h.click("fold-server-2000");
    assert!(h.rt.find("emoji-<:ferris:7002>").is_none());
    h.click("emoji-button");
    h.click("emoji-button");
    assert!(h.rt.find("fold-server-2000").is_some());
    assert!(h.rt.find("emoji-<:ferris:7002>").is_none());
    assert!(h.state().settings.picker.folded.contains("server-2000"));
}

#[test]
fn the_side_icons_jump_to_a_section() {
    let mut h = in_general();
    h.click("emoji-button");
    h.click("jump-standard");
    h.frames_until(|rt| {
        let panel = rt.state.client().unwrap().emoji.as_ref().unwrap();
        panel.emoji.top_section().unwrap().id == "people"
    });
    h.change(|state| state.emoji_field().insert("fire"));
    h.frames_until(|rt| rt.find("emoji-🔥").is_some());
    h.click("shortcut-server-2000");
    h.frames_until(|rt| rt.find("emoji-<:ferris:7002>").is_some());
    assert!(
        h.state()
            .client()
            .unwrap()
            .emoji
            .as_ref()
            .unwrap()
            .query
            .text
            .is_empty()
    );
}

fn key(h: &mut Harness, key: Key) {
    h.rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
}

#[test]
fn arrows_and_enter_pick_an_emoji() {
    let mut h = in_general();
    h.click("emoji-button");
    h.click("emoji-search");
    h.rt.key(KeyEvent {
        key: Key::Text("heart".into()),
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    let chosen = |h: &Harness| {
        let panel = h.state().client().unwrap().emoji.as_ref().unwrap();
        panel.chosen().unwrap().tag.clone()
    };
    assert_eq!(chosen(&h), "❤️");
    key(&mut h, Key::Down);
    let below = chosen(&h);
    assert_ne!(below, "❤️");
    key(&mut h, Key::Up);
    key(&mut h, Key::Enter);
    assert_eq!(h.state().client().unwrap().composer.text, "❤️");
}

#[test]
fn escape_closes_the_skin_tones_before_the_picker() {
    let mut h = in_general();
    h.click("emoji-button");
    h.click("tone-button");
    assert!(h.rt.find("tones").is_some());
    key(&mut h, Key::Escape);
    assert!(h.rt.find("tones").is_none());
    assert!(h.rt.find("emoji-panel").is_some());
    h.click("tone-button");
    h.click("tone-3");
    assert_eq!(h.state().settings.picker.tone, 3);
    assert!(h.rt.find("tones").is_none());
    h.change(|state| state.pick_emoji(Some("👍🏽".to_owned())));
    assert_eq!(h.state().client().unwrap().composer.text, "👍🏽");
}

#[test]
fn standard_packs_can_be_sent() {
    let mut h = in_general();
    h.click("emoji-button");
    h.click("picker-stickers");
    h.frames_until(|rt| rt.find("sticker-7302").is_some());
    h.click("sticker-7302");
    assert_eq!(sent(&mut h)["sticker_ids"], json!(["7302"]));
}

#[test]
fn two_friends_make_a_group_and_one_opens_the_old_conversation() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let channels = "/users/@me/channels";
    h.click("new-conversation");
    h.click("invite-1001");
    h.click("group-create");
    h.frames_until(|rt| rt.state.client().unwrap().channel == Some(ChannelId::new(5000)));
    assert!(posted(&h.rt, "POST", channels).is_empty());

    h.click("friends-entry");
    h.click("new-conversation");
    h.click("invite-1001");
    h.click("invite-1002");
    h.click("group-create");
    h.frames_until(|rt| !posted(rt, "POST", channels).is_empty());
    assert_eq!(
        posted(&h.rt, "POST", channels).remove(0),
        json!({"recipients": ["1001", "1002"]})
    );
}

#[test]
fn friends_can_be_searched_and_removed_from_the_menu() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.frames_until(|rt| rt.find("friend-1002").is_some());
    h.change(|state| state.friend_search().insert("gra"));
    h.click("friend-search");
    assert!(h.rt.find("friend-1001").is_none());
    h.click("friend-more-1002");
    h.click("friend-remove");
    assert_eq!(
        h.state().client().unwrap().confirm,
        Some(Confirm::Unfriend(UserId::new(1002)))
    );
}

#[test]
fn contact_details_stay_hidden_until_asked_for() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("open-settings");
    let shown = |h: &Harness, wanted: &str| h.texts().iter().any(|text| text == wanted);
    assert!(shown(&h, "***@example.com"));
    assert!(!shown(&h, "you@example.com"));
    h.click("settings-reveal");
    assert!(shown(&h, "you@example.com"));
    h.click("close-settings");
    h.click("open-settings");
    assert!(!shown(&h, "you@example.com"));
}

#[test]
fn a_starred_gif_shows_up_under_favorites() {
    let star_label = |h: &Harness, key: &str| {
        h.rt.elements()
            .into_iter()
            .find(|element| !element.exiting && element.key.as_deref() == Some(key))
            .and_then(|element| element.label)
            .unwrap()
    };
    let mut h = in_general();
    h.click("emoji-button");
    h.click("picker-gifs");
    h.frames_until(|rt| rt.find("gif-trending").is_some());
    h.click("gif-trending");
    h.frames_until(|rt| rt.find("gif-star-1").is_some());
    assert_eq!(star_label(&h, "gif-star-1"), "Add to favorites");
    h.click("gif-star-1");
    let saved = "/users/@me/settings-proto/2";
    h.frames_until(|rt| !posted(rt, "PATCH", saved).is_empty());
    assert!(posted(&h.rt, "POST", MESSAGES).is_empty());
    h.click("gif-back");
    h.click("gif-favorites");
    h.frames_until(|rt| rt.find("gif-star-0").is_some());
    assert_eq!(star_label(&h, "gif-star-0"), "Remove from favorites");
    h.click("gif-0");
    assert_eq!(sent(&mut h)["content"], "https://example.com/gifs/2");
    assert!(posted(&h.rt, "POST", "/gifs/select").is_empty());
}

#[test]
fn categories_are_only_asked_for_once() {
    let mut h = in_general();
    h.change(|state| state.settings.picker.tab = crate::emoji::Tab::Gifs);
    for _ in 0..3 {
        h.click("emoji-button");
        h.frames_until(|rt| rt.find("gif-trending").is_some());
        h.click("emoji-button");
        assert!(h.rt.find("emoji-panel").is_none());
    }
    let requests = h.state().backend.replay.as_ref().unwrap().requests();
    let asked = requests
        .iter()
        .filter(|request| request.path.starts_with("/gifs/trending?"));
    assert_eq!(asked.count(), 1);
}

#[test]
fn an_emoji_name_turns_into_the_emoji() {
    let mut h = in_general();
    h.change(|state| state.composer_field().insert("nice :fire"));
    h.change(|state| state.composer_changed());
    h.change(|state| state.composer_field().insert(":"));
    h.change(|state| state.composer_changed());
    assert_eq!(h.state().client().unwrap().composer.text, "nice 🔥");
    h.change(|state| state.composer_field().insert(" :wave: :ferris:"));
    h.change(|state| state.send());
    assert_eq!(sent(&mut h)["content"], "nice 🔥 👋 <:ferris:7002>");
}
