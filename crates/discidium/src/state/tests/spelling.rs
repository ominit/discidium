use super::*;

fn marks_teh(text: &str) -> Vec<(usize, usize)> {
    text.match_indices("teh")
        .map(|(at, word)| (at, at + word.len()))
        .collect()
}

fn typed(text: &str) -> Harness {
    let mut h = in_general();
    h.click("composer");
    h.rt.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    h
}

#[cfg(target_os = "linux")]
fn right_click_start(h: &mut Harness, key: &str) {
    let [left, top, _, height] = area(h, key).unwrap();
    let (x, y) = (left + 8.0, top + height * 0.5);
    h.rt.pointer_move(x, y);
    h.rt.secondary_down(x, y);
    h.rt.secondary_up(x, y);
    h.rt.frame(0.0);
}

fn message(h: &Harness) -> &str {
    &h.state().client().unwrap().composer.text
}

#[test]
fn a_misspelled_message_is_sent_as_written() {
    let _checker = rune::spell::with_test_misspelled(marks_teh);
    let mut h = typed("teh fox");
    assert_eq!(message(&h), "teh fox");
    h.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    h.frames_until(|rt| !posted(rt, "POST", "/channels/2101/messages").is_empty());
    let sent = posted(&h.rt, "POST", "/channels/2101/messages").remove(0);
    assert_eq!(sent["content"], "teh fox");
}

#[cfg(target_os = "linux")]
#[test]
fn a_misspelled_word_can_be_added_to_the_dictionary_for_good() {
    let _checker = rune::spell::with_test_misspelled(marks_teh);
    let dir = tempfile::tempdir().unwrap();
    let store = crate::settings::Store::at(dir.path().join("settings.json"));
    let mut h = typed("teh fox");
    h.change(|state| state.backend.settings = store.clone());
    right_click_start(&mut h, "composer");
    let learned = rune::spell::thread_learn_count();
    h.click("field-learn-spelling");
    h.rt.frame(0.0);
    assert!(h.state().field_menu.open.is_none());
    assert_eq!(rune::spell::thread_learn_count(), learned + 1);
    assert_eq!(message(&h), "teh fox");
    assert!(store.load().learned_words.contains("teh"));

    let _restarted = Harness::build_with(Recording::demo(), None, None, store, Pictures::Off);
    assert_eq!(rune::spell::thread_learn_count(), learned + 2);
}

#[cfg(target_os = "linux")]
#[test]
fn only_misspelled_words_offer_spelling_help() {
    let _checker = rune::spell::with_test_misspelled(marks_teh);
    for text in ["fox teh", "`teh` fox", "/teh fox"] {
        let mut h = typed(text);
        right_click_start(&mut h, "composer");
        assert!(h.rt.find("field-paste").is_some(), "{text}");
        assert!(h.rt.find("field-learn-spelling").is_none(), "{text}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn the_message_box_menu_edits_text_and_turns_checking_off() {
    let _checker = rune::spell::with_test_misspelled(marks_teh);
    let mut h = typed("teh fox");
    right_click_start(&mut h, "composer");
    h.click("field-select-all");
    h.rt.frame(0.0);
    assert_eq!(h.change(|state| state.composer_field().range()), (0, 7));

    right_click_start(&mut h, "composer");
    h.click("field-cut");
    h.rt.frame(0.0);
    assert_eq!(message(&h), "");

    right_click_start(&mut h, "composer");
    h.click("field-spellcheck");
    assert!(!h.state().settings.spellcheck);

    h.rt.key(KeyEvent {
        key: Key::Text("teh".into()),
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert_eq!(message(&h), "teh");
    right_click_start(&mut h, "composer");
    assert!(h.rt.find("field-learn-spelling").is_none());
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert!(h.state().field_menu.open.is_none());

    h.rt.frame(0.0);
    h.change_with_tx(|_, tx| tx.resolve_field_menu(Some("select-all")));
    h.rt.frame(0.0);
    let (start, end) = h.change(|state| state.composer_field().range());
    assert_eq!(start, end, "a dismissed menu can no longer be answered");
}

#[cfg(target_os = "linux")]
#[test]
fn a_tall_spelling_menu_scrolls_to_its_last_item() {
    use rune::{FieldMenuRequest, PointerPress, PopupItem, PopupMenu};
    let mut h = typed("teh fox");
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.right_click("composer");
    h.change(|s| {
        let request = s.field_menu.open.take().unwrap();
        let menu = PopupMenu::new()
            .items((0..5).map(|i| PopupItem::new(format!("suggestion-{i}"), "the")))
            .separator()
            .items((0..5).map(|i| PopupItem::new(format!("action-{i}"), "Action")))
            .separator()
            .item(PopupItem::new("spellcheck", "Check spelling"));
        s.field_menu.open = Some(FieldMenuRequest::new(
            Some("composer".to_owned()),
            request.field_path().to_owned(),
            PointerPress { x: 400.0, y: 240.0 },
            menu,
        ));
    });
    let (x, y) = h.point_at("field-menu");
    h.rt.wheel(x, y, -500.0);
    h.rt.frame(0.5);
    let [_, top, _, height] = area(&h, "field-menu").unwrap();
    let [_, last, _, size] = area(&h, "field-spellcheck").unwrap();
    assert!(top >= 0.0 && top + height <= 480.0);
    assert!(
        last >= top && last + size <= top + height && size >= 30.0,
        "item {last}+{size}, menu {top}+{height}"
    );
    h.click("field-spellcheck");
    assert!(!h.state().settings.spellcheck);
}
