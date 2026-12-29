mod calls;
mod chat;
mod navigation;
mod pickers;
mod spelling;

use rune::Key;

use chat::{Chat, FRAME};

#[test]
fn scroll_long_chat() {
    let mut chat = Chat::open().unwrap();
    let (x, y) = chat.ui.find("conversation").unwrap();
    assert!(chat.rows().contains(&3005));
    chat.measure(8, |chat| {
        for _ in 0..60 {
            chat.ui.wheel(x, y, 96.0);
            chat.ui.frame(FRAME);
        }
    });
    let rows = chat.rows();
    assert!(rows.iter().all(|id| *id < 3005), "{rows:?}");
    assert!(!chat.ui.state.client().unwrap().at_bottom);
    assert!(chat.ui.find("scroll-bottom").is_some());
    chat.click("scroll-bottom").unwrap();
    chat.settle();
    assert!(chat.rows().contains(&3005));
}

#[test]
fn resize_long_chat() {
    let mut chat = Chat::open().unwrap();
    let before = chat.ui.find("composer").unwrap();
    chat.measure(2 * 24 + 8, |chat| {
        for i in 1..=24u16 {
            let i = f32::from(i);
            chat.ui
                .set_viewport((1200.0 - i * 20.0, 760.0 - i * 10.0), 1.0);
            chat.ui.frame(FRAME);
        }
    });
    let (x, y) = chat.ui.find("composer").unwrap();
    assert!(
        x < before.0 && y < before.1 && x < 720.0 && y < 520.0,
        "{x}, {y}"
    );
    assert!(chat.rows().contains(&3005));
    chat.click("composer").unwrap();
    chat.press(Key::Text("draft".into()));
    assert_eq!(chat.ui.state.client().unwrap().composer.text, "draft");
}

#[test]
fn type_mention() {
    let mut chat = Chat::open().unwrap();
    chat.click("composer").unwrap();
    let keys: Vec<_> = "Could you take a look @writer041"
        .chars()
        .map(|c| Key::Text(c.to_string()))
        .collect();
    chat.measure(u64::try_from(keys.len()).unwrap() + 8, |chat| {
        for key in keys {
            chat.press(key);
        }
    });
    assert!(chat.ui.find("completion-0").is_some());
    assert!(chat.ui.find_by_role("option", "@writer041").is_ok());
    chat.press(Key::Tab);
    let draft = &chat.ui.state.client().unwrap().composer;
    assert_eq!(draft.pills().next().unwrap().1, "<@10041>");
    assert!(chat.ui.find("completion").is_none());
}

#[test]
fn switch_cached_channels() {
    let mut chat = Chat::open().unwrap();
    chat.click("composer").unwrap();
    chat.press(Key::Text("half a thought".into()));
    chat.click("channel-2102").unwrap();
    chat.until("second channel", |ui| ui.find("msg-3203").is_some())
        .unwrap();
    chat.settle();
    chat.click("channel-2101").unwrap();
    chat.settle();
    chat.measure(3 * 10 + 8, |chat| {
        for _ in 0..5 {
            chat.click("channel-2102").unwrap();
            assert!(chat.ui.find("msg-3203").is_some());
            chat.click("channel-2101").unwrap();
            assert!(chat.ui.find("msg-3005").is_some());
        }
    });
    assert_eq!(
        chat.ui.state.client().unwrap().composer.text,
        "half a thought"
    );
}

#[test]
fn return_to_older_messages() {
    let mut chat = Chat::open().unwrap();
    chat.click("channel-2102").unwrap();
    chat.until("second channel", |ui| ui.find("msg-3203").is_some())
        .unwrap();
    chat.click("channel-2101").unwrap();
    chat.settle();
    let (x, y) = chat.ui.find("conversation").unwrap();
    chat.ui.wheel(x, y, 5600.0);
    chat.settle();
    assert!(!chat.rows().contains(&3005));
    let (key, top) = chat
        .ui
        .elements()
        .into_iter()
        .filter(|row| !row.exiting)
        .find_map(|row| {
            let key = row.key?;
            let [_, top, _, height] = row.rect;
            (key.starts_with("msg-") && top <= y && top + height > y).then_some((key, top))
        })
        .unwrap();
    chat.measure(3 * 10 + 8, |chat| {
        for _ in 0..5 {
            chat.click("channel-2102").unwrap();
            assert!(chat.ui.find("msg-3203").is_some());
            chat.click("channel-2101").unwrap();
            assert!(chat.ui.find(&key).is_some());
        }
    });
    chat.settle();
    let restored = chat
        .ui
        .elements()
        .into_iter()
        .find(|row| !row.exiting && row.key.as_deref() == Some(&key))
        .unwrap();
    assert!(
        (restored.rect[1] - top).abs() <= 1.0,
        "{key}: {top} to {}",
        restored.rect[1]
    );
}

#[test]
fn idle_in_long_chat() {
    let mut chat = Chat::open().unwrap();
    chat.measure(2, |chat| {
        for _ in 0..120 {
            chat.ui.frame(FRAME);
        }
    });
    assert!(chat.rows().contains(&3005));
}

#[test]
fn hold_typing_indicator() {
    let mut chat = Chat::open().unwrap();
    chat.ui.state.replay_server().unwrap().dispatch(
        "TYPING_START",
        serde_json::json!({"channel_id": "2101", "user_id": "1001", "timestamp": 1}),
    );
    chat.until("typing indicator", |ui| {
        ui.state
            .client()
            .unwrap()
            .snapshot
            .channel
            .as_ref()
            .unwrap()
            .typing
            .is_some()
    })
    .unwrap();
    chat.settle();
    chat.measure(2, |chat| {
        for _ in 0..30 {
            chat.ui.frame(FRAME);
        }
    });
    assert!(
        chat.ui
            .elements()
            .iter()
            .any(|el| el.text.as_deref() == Some("Ada is typing..."))
    );
}
