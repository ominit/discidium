mod panels;
mod renders;

use rune::ElementInfo;

use super::*;

const SMALL: (f32, f32) = (720.0, 480.0);
const WINDOWS: [(f32, f32); 4] = [SMALL, (1200.0, 760.0), (1920.0, 1080.0), (2560.0, 1440.0)];

#[derive(Debug, Clone, Copy)]
struct Rect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Rect {
    #[track_caller]
    fn contains(self, child: Self) {
        assert!(
            self.left <= child.left
                && child.right <= self.right
                && self.top <= child.top
                && child.bottom <= self.bottom,
            "{child:?} outside {self:?}"
        );
    }

    #[track_caller]
    fn centered(self, child: Self) {
        self.contains(child);
        assert!(
            (self.left + self.right - child.left - child.right).abs() <= 2.0
                && (self.top + self.bottom - child.top - child.bottom).abs() <= 2.0,
            "{child:?} off center in {self:?}"
        );
    }
}

struct Layout {
    window: (f32, f32),
    elements: Vec<ElementInfo>,
}

fn layout(h: &mut Harness, window: (f32, f32)) -> Layout {
    h.rt.set_viewport(window, 1.0);
    h.rt.frame(0.0);
    h.rt.frame(0.5);
    h.rt.frame(0.5);
    Layout {
        window,
        elements: h.rt.elements(),
    }
}

impl Layout {
    #[track_caller]
    fn visible(&self, name: &str, matches: impl Fn(&ElementInfo) -> bool) -> Rect {
        let el = self
            .elements
            .iter()
            .find(|el| !el.exiting && matches(el))
            .unwrap_or_else(|| panic!("missing {name} at {:?}", self.window));
        let [left, top, w, h] = el.rect;
        let right = left + w;
        let bottom = top + h;
        assert!(
            w > 0.0
                && h > 0.0
                && el.opacity * el.layer_opacity > 0.0
                && left >= 0.0
                && top >= 0.0
                && right <= self.window.0
                && bottom <= self.window.1
                && el
                    .visible
                    .iter()
                    .zip(el.rect)
                    .all(|(visible, size)| (visible - size).abs() <= 0.5),
            "{name} at {:?}: {:?}, visible {:?}, opacity {}",
            self.window,
            el.rect,
            el.visible,
            el.opacity
        );
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[track_caller]
    fn key(&self, key: &str) -> Rect {
        self.visible(key, |el| el.key.as_deref() == Some(key))
    }

    #[track_caller]
    fn text(&self, words: &str) -> Rect {
        self.visible(words, |el| {
            el.text.as_deref() == Some(words) && !el.text_cut
        })
    }
}

#[test]
fn chat_fills_the_space_between_the_sidebars() {
    let mut h = in_general();
    h.frames_until(|rt| rt.find("member-1001").is_some());
    for window in WINDOWS {
        let ui = layout(&mut h, window);
        let sidebar = ui.key("sidebar");
        let chat = ui.key("chat");
        let header = ui.key("chat-header");
        let composer = ui.key("composer-box");
        assert_eq!(ui.key("rail").right, sidebar.left);
        sidebar.contains(ui.key("channel-2101"));
        assert!(sidebar.bottom <= ui.key("user-panel").top);
        assert_eq!(sidebar.right, chat.left);
        assert_eq!(ui.key("sidebar-header").bottom, header.bottom);
        assert_eq!(header.bottom, chat.top);
        header.contains(ui.key("search-box"));
        header.contains(ui.visible("general", |el| {
            el.key.as_deref() == Some("channel-title")
                && el.text.as_deref() == Some("general")
                && !el.text_cut
        }));
        assert!(ui.key("channel-title").right <= ui.key("pins-button").left);
        chat.contains(composer);
        let input = ui.key("composer");
        composer.contains(input);
        assert!(input.right <= ui.key("emoji-button").left);
        composer.contains(ui.key("send-button"));
        assert!(chat.right - chat.left >= 400.0);
        if window == SMALL {
            assert!(h.rt.find("members").is_none());
            assert_eq!(chat.right, window.0);
        } else {
            let members = ui.key("members");
            assert_eq!(chat.right, members.left);
            assert_eq!(members.right, window.0);
            members.contains(ui.key("member-1001"));
        }
    }
}

#[test]
fn empty_pins_move_to_the_left_instead_of_squeezing_chat() {
    let mut h = in_general();
    h.click("channel-2102");
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    h.click("pins-button");
    h.frames_until(|rt| rt.find("pins-empty").is_some());
    for window in WINDOWS {
        let ui = layout(&mut h, window);
        let pins = ui.key("pins");
        let chat = ui.key("chat");
        let title = ui.text("Nothing pinned");
        let detail = ui.text("This channel doesn't have any pinned messages yet.");
        pins.contains(ui.key("pins-close"));
        pins.contains(title);
        pins.contains(detail);
        assert!(title.bottom <= detail.top);
        assert!(chat.right - chat.left >= 400.0);
        if window == SMALL {
            assert!(h.rt.find("sidebar").is_none());
            assert_eq!(pins.right, chat.left);
            assert!(pins.bottom <= ui.key("user-panel").top);
        } else {
            assert_eq!(ui.key("sidebar").right, chat.left);
            assert_eq!(chat.right, pins.left);
            assert_eq!(pins.right, window.0);
        }
    }
}

#[test]
fn retry_and_loading_stay_in_the_message_area() {
    let mut h = in_general();
    h.state().backend.replay.as_ref().unwrap().respond(
        "GET",
        "/channels/2103/messages?limit=50",
        403,
        json!({"code": 50001, "message": "Missing Access"}),
    );
    h.click("channel-2103");
    h.frames_until(|rt| rt.find("history-error").is_some());
    for window in WINDOWS {
        let ui = layout(&mut h, window);
        let error = ui.key("history-error");
        let retry = ui.key("retry-history");
        let title = ui.text("Messages didn't load");
        error.contains(title);
        error.contains(retry);
        assert!(title.bottom < retry.top);
        assert!(error.bottom <= ui.key("composer-area").top);
    }

    h.change(|s| s.client_mut().unwrap().history_error = None);
    for window in WINDOWS {
        let ui = layout(&mut h, window);
        let loading = ui.key("history-loading");
        let spinner = ui.visible("spinner", |el| el.role == "progressbar");
        loading.centered(spinner);
        assert_eq!(loading.top, ui.key("chat-header").bottom);
        assert_eq!(loading.bottom, ui.key("composer-area").top);
    }
}

#[test]
fn the_account_menu_and_dialog_keep_both_rows_and_their_actions_in_view() {
    let mut h = in_general();
    h.change(|s| {
        let other = SavedAccount {
            account: Account {
                kind: AccountKind::User,
                token: "second".into(),
            },
            name: Some("A second account with a long name".into()),
            picture: None,
        };
        s.windows.parked_mut().push(other.into());
    });
    h.click("status-picker");
    h.frames_until(|rt| rt.find("edit-profile").is_some());
    h.click("user-accounts");
    h.rt.pointer_move(1.0, 1.0);
    for window in WINDOWS {
        let ui = layout(&mut h, window);
        let menu = ui.key("user-accounts-menu");
        let [left, _, width, _] = area(&h, "user-accounts").unwrap();
        assert!(left + width <= menu.left);
        let current = ui.key("account-current");
        let other = ui.key("account-0");
        let pop_out = ui.key("pop-out-account-0");
        menu.contains(pop_out);
        assert!(other.right <= pop_out.left);
        assert!(other.top <= pop_out.top && pop_out.bottom <= other.bottom);
        let manage = ui.key("manage-accounts");
        menu.contains(current);
        menu.contains(other);
        menu.contains(manage);
        assert!(other.bottom <= current.top && current.bottom <= manage.top);
    }

    h.click("manage-accounts");
    for window in WINDOWS {
        let ui = layout(&mut h, window);
        let card = ui.key("accounts");
        ui.key("accounts-overlay").centered(card);
        let list = ui.key("accounts-list");
        let active = ui.key("log-out-current");
        let parked = ui.key("log-out-0");
        let add = ui.key("add-account");
        card.contains(list);
        card.contains(add);
        list.contains(active);
        list.contains(parked);
        assert!(parked.bottom <= active.top);
        let close = ui.key("close-accounts");
        card.contains(close);
        assert!(ui.text("Manage accounts").right <= close.left);
        assert!(close.bottom <= list.top && list.bottom <= add.top);
    }
}

#[test]
fn all_friend_tabs_fit_beside_the_sidebar() {
    let mut h = Harness::demo();
    h.frames_until(|rt| rt.find("friend-1001").is_some());
    for window in WINDOWS {
        let ui = layout(&mut h, window);
        let tabs = ui.key("friends-tabs");
        for key in [
            "friends-online",
            "friends-all",
            "friends-pending",
            "friends-add",
        ] {
            tabs.contains(ui.key(key));
        }
        tabs.contains(ui.text("Add friend"));
    }
}
