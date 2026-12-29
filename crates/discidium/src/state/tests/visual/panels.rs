use super::*;
use crate::settings::SIDEBAR_WIDTH;

fn members(h: &mut Harness, window: (f32, f32), shown: bool) -> Layout {
    h.rt.pointer_move(1.0, 1.0);
    let ui = layout(h, window);
    let (label, fill) = if shown {
        ("Hide members", crate::view::palette().selected)
    } else {
        ("Show members", rune::Color::TRANSPARENT)
    };
    let button = ui.visible(label, |el| {
        el.key.as_deref() == Some("toggle-members")
            && el.accessible_name.as_deref() == Some(label)
            && el.fill == fill
    });
    ui.key("chat-header").contains(button);
    assert_eq!(h.rt.find("members").is_some(), shown);
    ui
}

fn press(h: &mut Harness, key: Key) {
    h.rt.key(KeyEvent {
        key,
        mods: Mods::NONE,
    });
    h.rt.frame(0.0);
}

#[test]
fn members_use_the_left_pane_only_when_asked_below_the_width_limit() {
    let mut h = Harness::with_pictures();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("member-1001").is_some());
    for sidebar in [SIDEBAR_WIDTH, 320] {
        h.change(|s| s.change_settings(|settings| settings.sidebar_width = sidebar));
        let limit = 960.0 + f32::from(sidebar - SIDEBAR_WIDTH);
        for window in [SMALL, (limit - 1.0, 480.0)] {
            let ui = members(&mut h, window, false);
            assert_eq!(ui.key("sidebar").right, ui.key("chat").left);
            h.click("toggle-members");
            let ui = members(&mut h, window, true);
            let list = ui.key("members");
            list.contains(ui.key("member-1001"));
            assert_eq!(list.right, ui.key("chat").left);
            assert_eq!(ui.key("chat").right, window.0);
            assert!(list.bottom <= ui.key("user-panel").top);
            assert!(h.rt.find("sidebar").is_none());
            assert!(h.state().settings.show_members);
            h.click("toggle-members");
            members(&mut h, window, false);
            assert!(h.state().settings.show_members);
        }
        for width in [limit, 1079.0, 1080.0, 1200.0] {
            let ui = members(&mut h, (width, 760.0), true);
            assert_eq!(ui.key("sidebar").right, ui.key("chat").left);
            assert_eq!(ui.key("chat").right, ui.key("members").left);
            assert_eq!(ui.key("members").right, width);
        }
    }
}

#[test]
fn narrow_members_leave_the_saved_wide_preference_alone() {
    let mut h = in_general();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path().join("settings.json"));
    h.change(|s| s.backend.settings = store.clone());
    let wide = (960.0, 480.0);
    members(&mut h, wide, true);
    h.click("toggle-members");
    members(&mut h, wide, false);
    assert!(!store.load().show_members);

    members(&mut h, SMALL, false);
    h.click("toggle-members");
    members(&mut h, SMALL, true);
    assert!(!h.state().settings.show_members);
    assert!(!store.load().show_members);
    h.click("member-1001");
    let ui = layout(&mut h, SMALL);
    assert!(ui.key("profile").left >= ui.key("members").right);
    press(&mut h, Key::Escape);
    members(&mut h, SMALL, true);
    press(&mut h, Key::Escape);
    members(&mut h, SMALL, false);

    h.click("toggle-members");
    members(&mut h, wide, false);
    members(&mut h, SMALL, false);
    h.click("channel-2102");
    h.frames_until(|rt| rt.find("toggle-members").is_some());
    h.click("toggle-members");
    h.click("go-back");
    let ui = members(&mut h, SMALL, false);
    ui.key("sidebar").contains(ui.key("channel-2101"));
    assert!(!store.load().show_members);

    members(&mut h, wide, false);
    h.click("pins-button");
    h.click("toggle-members");
    members(&mut h, wide, true);
    assert!(h.rt.find("pins").is_none());
    assert!(store.load().show_members);
}

#[test]
fn the_last_opened_panel_replaces_the_previous_one() {
    let mut h = in_general();
    for window in WINDOWS {
        layout(&mut h, window);
        h.click("open-mentions");
        h.frames_until(|rt| rt.find("search-hit-3005").is_some());
        h.click("pins-button");
        h.frames_until(|rt| rt.find("pin-3003").is_some());
        members(&mut h, window, false);
        assert!(h.rt.find("search-panel").is_none());
        press(&mut h, Key::Escape);
        assert!(h.rt.find("pins").is_none());
        assert!(h.rt.find("search-panel").is_none());

        h.click("pins-button");
        h.click("open-mentions");
        members(&mut h, window, false);
        assert!(h.rt.find("search-panel").is_some());
        h.click("search-close");
        assert!(h.rt.find("pins").is_none());

        h.click("pins-button");
        h.change(|s| s.search_field().clear());
        h.click("search");
        press(&mut h, Key::Text("share".into()));
        press(&mut h, Key::Enter);
        members(&mut h, window, false);
        assert!(h.rt.find("search-panel").is_some());
        h.click("pins-button");
        assert!(h.rt.find("pins").is_some());
        assert!(h.rt.find("search-panel").is_none());
        h.click("toggle-members");
        members(&mut h, window, true);
        assert!(h.rt.find("pins").is_none());
        assert!(h.state().settings.show_members);

        h.click("open-mentions");
        members(&mut h, window, false);
        h.click("toggle-members");
        members(&mut h, window, true);
        assert!(h.rt.find("search-panel").is_none());
        h.click("open-mentions");
        press(&mut h, Key::Escape);
        members(&mut h, window, window != SMALL);
        assert!(h.rt.find("search-panel").is_none());
        assert!(h.rt.find("pins").is_none());
    }
}
