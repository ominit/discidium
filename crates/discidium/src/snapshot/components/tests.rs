use serde_json::json;

use super::*;

fn items(value: &Value) -> Vec<ComponentItem> {
    let nobody = |_: UserId| None;
    let nowhere = |_: ChannelId| None;
    let no_role = |_: RoleId| None;
    let names = Names {
        user: &nobody,
        channel: &nowhere,
        role: &no_role,
        color: &|_| None,
        avatar: &|_| None,
        today: None,
    };
    component_items(value.as_array().unwrap(), &names)
}

#[test]
fn bot_layouts_keep_their_text_images_and_buttons() {
    let items = items(&json!([{
        "type": 17, "accent_color": 255, "components": [
            {"type": 10, "content": "**Deployed**"},
            {"type": 14},
            {"type": 9, "components": [{"type": 10, "content": "Details"}], "accessory": {
                "type": 11,
                "media": {"url": "https://cdn.example/a.png", "width": 100, "height": 50},
            }},
            {"type": 1, "components": [
                {"type": 2, "style": 5, "label": "Open", "url": "https://example.com"},
                {"type": 2, "style": 4, "label": "Roll back", "custom_id": "back"},
                {"type": 2, "style": 1, "label": "Off", "custom_id": "x", "disabled": true},
            ]},
            {"type": 999},
        ],
    }]));
    let [ComponentItem::Container { color, items }] = items.as_slice() else {
        panic!("expected a container, got {items:?}");
    };
    assert_eq!(*color, Some(255));
    let [
        ComponentItem::Text(title),
        ComponentItem::Divider,
        ComponentItem::Section { thumbnail, .. },
        ComponentItem::Buttons(buttons),
    ] = items.as_slice()
    else {
        panic!("unexpected items {items:?}");
    };
    assert_eq!(title.text, "Deployed");
    assert!(thumbnail.is_some());
    let targets: Vec<&ButtonTarget> = buttons.iter().map(|button| &button.target).collect();
    assert_eq!(
        targets,
        [
            &ButtonTarget::Url("https://example.com".to_owned()),
            &ButtonTarget::Custom("back".to_owned()),
            &ButtonTarget::None,
        ]
    );
}

#[test]
fn buttons_never_open_anything_but_web_links() {
    let items = items(&json!([{"type": 1, "components": [
        {"type": 2, "style": 5, "label": "Run", "url": "file:///etc/passwd"},
    ]}]));
    let [ComponentItem::Buttons(buttons)] = items.as_slice() else {
        panic!("unexpected items {items:?}");
    };
    assert_eq!(buttons[0].target, ButtonTarget::None);
}

#[test]
fn polls_show_shares_and_time_left() {
    let poll: Poll = serde_json::from_value(json!({
        "question": {"text": "Tabs?"},
        "answers": [
            {"answer_id": 1, "poll_media": {"text": "Yes", "emoji": {"name": "👍"}}},
            {"answer_id": 2, "poll_media": {"text": "No", "emoji": {"name": "nope", "id": "77"}}},
        ],
        "expiry": "1970-01-01T02:00:00+00:00",
        "results": {"answer_counts": [
            {"id": 1, "count": 3, "me_voted": true}, {"id": 2, "count": 1, "me_voted": false},
        ]},
    }))
    .unwrap();
    let open = poll_item(&poll, 0);
    assert!(open.open);
    assert_eq!(
        (open.votes.as_str(), open.time.as_str()),
        ("4 votes", "2h left")
    );
    assert!(open.voted() && !open.is_winner(&open.answers[0]));
    assert_eq!(open.answers[0].label, "Yes");
    assert_eq!(open.answers[0].emoji.as_deref(), Some("👍"));
    assert_eq!(open.answers[0].image, None);
    assert_eq!(
        (open.answers[1].label.as_str(), &open.answers[1].emoji),
        ("No", &None)
    );
    let picture = open.answers[1].image.as_deref().unwrap();
    assert!(picture.contains("/emojis/77."), "{picture}");
    assert_eq!((open.answers[0].percent, open.answers[1].percent), (75, 25));
    assert!(open.answers[0].mine);
    let closed = poll_item(&poll, 3 * 60 * 60 * 1000);
    assert!(!closed.open);
    assert_eq!(closed.time, "Poll closed");
    let winners = closed.answers.iter().map(|answer| closed.is_winner(answer));
    assert_eq!(winners.collect::<Vec<_>>(), [true, false]);
}

#[test]
fn forwarded_controls_keep_only_their_links() {
    let mut items = items(&json!([
        {"type": 1, "components": [
            {"type": 2, "style": 1, "label": "Approve", "custom_id": "yes"},
            {"type": 2, "style": 5, "label": "Open", "url": "https://example.com"},
        ]},
        {"type": 1, "components": [{"type": 3, "custom_id": "pick", "options": []}]},
    ]));
    deactivate(&mut items);
    let [
        ComponentItem::Buttons(buttons),
        ComponentItem::Select { menu, .. },
    ] = items.as_slice()
    else {
        panic!("unexpected items {items:?}");
    };
    assert_eq!(buttons[0].target, ButtonTarget::None);
    assert!(matches!(buttons[1].target, ButtonTarget::Url(_)));
    assert_eq!(menu["disabled"], true);
}
