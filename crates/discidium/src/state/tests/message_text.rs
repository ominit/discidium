use super::*;

const RAW: &str = "<@1000> Ship it. The borrow checker already reviewed it.";
const REQUEST: &str = "/translate_a/single?client=gtx&sl=auto&tl=fr&dt=t";

fn hover(h: &mut Harness) {
    h.point_at("msg-3005");
    h.rt.frame(0.5);
}

#[test]
fn copy_and_view_raw_preserve_tags_and_do_not_open_the_message_menu() {
    let mut h = in_general();
    let clipboard = rune::clipboard::memory();
    h.rt.use_clipboard(&clipboard);
    hover(&mut h);
    h.click("quick-raw-3005");
    assert_eq!(clipboard.text().unwrap().as_str(), RAW);
    assert!(h.rt.find("message-text").is_none());
    h.right_click("quick-raw-3005");
    assert!(h.rt.find("message-actions").is_none());
    assert!(h.texts().iter().any(|text| text == RAW));
    h.click("text-data");
    h.click("text-copy");
    let data: serde_json::Value = serde_json::from_str(&clipboard.text().unwrap()).unwrap();
    assert_eq!(data["content"], RAW);
    assert_eq!(data["id"], "3005");
    assert!(h.rt.find("message-text").is_none());
}

fn target_french(h: &mut Harness) {
    h.change(|s| s.client_mut().unwrap().translate_to = ("fr", "French"));
}

fn complete_translation(h: &mut Harness) {
    h.state().backend.replay.as_ref().unwrap().respond(
        "POST",
        REQUEST,
        200,
        json!([[["Envoyez-le. "], ["C'est bon."]], null, "en"]),
    );
}

#[test]
fn translate_is_one_click_inline_and_dismissible() {
    let mut h = in_general();
    target_french(&mut h);
    complete_translation(&mut h);
    hover(&mut h);
    h.click("quick-translate-3005");
    h.frames_until(|rt| {
        rt.elements()
            .iter()
            .any(|el| el.text.as_deref() == Some("Envoyez-le. C'est bon."))
    });
    assert!(h.rt.find("message-text").is_none());
    assert!(h.texts().contains(&"Translated from English".to_owned()));
    let fake = h.state().backend.replay.as_ref().unwrap();
    let sent: Vec<_> = fake
        .requests()
        .into_iter()
        .filter(|r| r.path == REQUEST)
        .collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].authorization, None);
    assert!(!sent[0].headers.contains_key("cookie"));
    assert!(!sent[0].headers.contains_key("x-super-properties"));
    h.point_at("translation-dismiss-3005");
    let [_, row_y, _, height] = area(&h, "msg-3005").unwrap();
    let [_, y, _, hgt] = area(&h, "translation-3005").unwrap();
    assert!(
        y > row_y && y + hgt <= row_y + height,
        "translation {y}+{hgt} outside message {row_y}+{height}"
    );
    h.click("translation-dismiss-3005");
    assert!(h.rt.find("translation-3005").is_none());
    assert_eq!(
        h.state()
            .client()
            .unwrap()
            .message(MessageId::new(3005))
            .unwrap()
            .raw,
        RAW
    );
}

#[test]
fn right_click_chooses_the_language_before_a_request_and_a_failure_can_retry() {
    let mut h = in_general();
    hover(&mut h);
    h.right_click("quick-translate-3005");
    let (x, y) = h.place("text-scroll-languages");
    h.rt.wheel(x, y, -120.0);
    h.rt.frame(0.5);
    let fake = h.state().backend.replay.as_ref().unwrap();
    assert!(
        !fake
            .requests()
            .iter()
            .any(|r| r.path.contains("translate_a"))
    );
    fake.respond("POST", REQUEST, 429, json!({}));
    complete_translation(&mut h);
    h.click("translate-to-fr");
    assert_eq!(h.state().client().unwrap().translate_to.0, "fr");
    h.frames_until(|rt| rt.find("translation-retry-3005").is_some());
    h.click("translation-retry-3005");
    h.frames_until(|rt| {
        rt.elements()
            .iter()
            .any(|el| el.text.as_deref() == Some("Translated from English"))
    });
    assert!(h.rt.find("translation-retry-3005").is_none());
}

#[test]
fn editing_or_deleting_the_source_invalidates_the_translation_and_raw_data() {
    let mut h = in_general();
    target_french(&mut h);
    complete_translation(&mut h);
    hover(&mut h);
    h.click("quick-translate-3005");
    assert!(h.rt.find("translation-3005").is_some());
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_UPDATE",
        json!({"id":"3005","channel_id":"2101","content":"Edited since preview"}),
    );
    h.frames_until(|rt| rt.find("translation-3005").is_none());
    hover(&mut h);
    h.right_click("quick-raw-3005");
    assert!(h.texts().contains(&"Edited since preview".to_owned()));
    h.state()
        .backend
        .replay
        .as_ref()
        .unwrap()
        .dispatch("MESSAGE_DELETE", json!({"id":"3005","channel_id":"2101"}));
    h.frames_until(|rt| rt.state.client().unwrap().message_text.is_none());
}

#[test]
fn hidden_spoilers_stay_local() {
    let mut h = in_general();
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_UPDATE",
        json!({"id":"3005","channel_id":"2101","content":"||a secret||"}),
    );
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .message(MessageId::new(3005))
            .unwrap()
            .raw
            == "||a secret||"
    });
    hover(&mut h);
    h.click("quick-translate-3005");
    assert!(
        h.texts()
            .contains(&"Reveal the spoiler before translating.".to_owned())
    );
    assert!(
        !h.state()
            .backend
            .replay
            .as_ref()
            .unwrap()
            .requests()
            .iter()
            .any(|r| r.path.contains("translate_a"))
    );
}

#[test]
fn the_text_buttons_fit_the_smallest_chat() {
    let mut h = in_general();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    hover(&mut h);
    let [left, _, width, _] = area(&h, "msg-3005").unwrap();
    let [x, _, w, _] = area(&h, "toolbar-3005").unwrap();
    assert!(
        left <= x && x + w <= left + width,
        "bar: {x}+{w}, row: {left}+{width}"
    );
    let [translate, _, side, _] = area(&h, "quick-translate-3005").unwrap();
    let [raw, ..] = area(&h, "quick-raw-3005").unwrap();
    assert!(translate + side <= raw && raw - translate < side + 3.0);
}

#[test]
fn translation_stays_reachable_beside_search_and_pins() {
    let mut h = in_general();
    h.rt.set_viewport((800.0, 480.0), 1.0);
    h.click("open-mentions");
    h.frames_until(|rt| rt.find("search-hit-3005").is_some());
    for (panel, close) in [("search-panel", "search-close"), ("pins", "pins-close")] {
        if panel == "pins" {
            h.rt.set_viewport((720.0, 480.0), 1.0);
            h.click("pins-button");
        }
        hover(&mut h);
        let [left, _, width, _] = area(&h, "chat").unwrap();
        let [x, _, w, _] = area(&h, "toolbar-3005").unwrap();
        let [other, _, side, _] = area(&h, panel).unwrap();
        assert!(other + side <= left || other >= left + width);
        assert!(
            left <= x && x + w <= left + width,
            "{panel}: bar {x}+{w} outside chat {left}+{width}"
        );
        h.click("quick-translate-3005");
        assert!(h.rt.find("translation-3005").is_some());
        h.click("translation-dismiss-3005");
        h.click(close);
        assert!(h.rt.find("channel-2101").is_some());
    }
}
