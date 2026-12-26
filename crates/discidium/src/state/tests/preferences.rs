use super::*;
use crate::settings::SIDEBAR_WIDTH;

fn client(h: &Harness) -> &ClientScreen {
    h.state().client().unwrap()
}

fn set(h: &mut Harness, page: &str, key: &str) {
    h.click("open-settings");
    h.click(page);
    h.click(key);
    h.click("close-settings");
}

fn says_typing(h: &Harness) -> usize {
    posted(&h.rt, "POST", "/channels/2101/typing").len()
}

fn type_text(h: &mut Harness, text: &str) {
    h.change(|state| state.composer_field().insert(text));
    h.change(|state| state.composer_changed());
}

#[test]
fn the_typing_button_hides_typing_until_pressed_again() {
    let mut h = in_general();
    assert!(h.rt.find("typing-button").is_none());
    set(&mut h, "settings-messages", "typing-switch");
    h.click("typing-button");
    type_text(&mut h, "quiet");
    for _ in 0..200 {
        h.rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(says_typing(&h), 0);
    h.click("typing-button");
    type_text(&mut h, " loud");
    h.frames_until(|rt| !posted(rt, "POST", "/channels/2101/typing").is_empty());

    h.click("typing-button");
    assert!(h.state().settings.silent_typing);
    set(&mut h, "settings-messages", "typing-switch");
    assert!(h.rt.find("typing-button").is_none());
    assert!(!h.state().settings.silent_typing);
}

#[test]
fn replies_start_without_a_ping_when_turned_off() {
    let mut h = in_general();
    set(&mut h, "settings-messages", "reply-pings");
    h.change(|state| state.reply_to(MessageId::new(3005)));
    h.click("composer");
    assert!(matches!(client(&h).draft, Draft::Reply { ping: false, .. }));
    h.click("reply-ping");
    assert!(matches!(client(&h).draft, Draft::Reply { ping: true, .. }));
}

#[test]
fn attachments_get_a_random_name_unless_switched_off() {
    let mut h = in_general();
    set(&mut h, "settings-messages", "hide-file-names");
    let dir = tempfile::tempdir().unwrap();
    let paths = ["secret plans.txt", "public.txt"].map(|name| dir.path().join(name));
    for path in &paths {
        std::fs::write(path, "words").unwrap();
    }
    h.change(|state| state.stage(paths.to_vec()));
    h.click("composer");
    let public = client(&h).files[1].id;
    h.click(&format!("file-name-{public}"));
    let hidden = client(&h).files[0].name.clone();
    h.change(|state| state.send());
    h.frames_until(|rt| !posted(rt, "POST", "/channels/2101/messages").is_empty());
    let sent = posted(&h.rt, "POST", "/channels/2101/messages").remove(0);
    assert_eq!(sent["attachments"][0]["filename"], hidden);
    assert!(!hidden.contains("secret"));
    assert_eq!(sent["attachments"][1]["filename"], "public.txt");
}

#[test]
fn one_attachment_can_hide_its_name_with_the_setting_off() {
    let mut h = in_general();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secret plans.txt");
    std::fs::write(&path, "words").unwrap();
    h.change(|state| state.stage(vec![path]));
    h.click("composer");
    let id = client(&h).files[0].id;
    assert_eq!(client(&h).files[0].name, "secret plans.txt");
    h.click(&format!("file-name-{id}"));
    assert!(!client(&h).files[0].name.contains("secret"));
    h.click(&format!("file-name-{id}"));
    assert_eq!(client(&h).files[0].name, "secret plans.txt");
}

#[test]
fn links_are_cleaned_when_sending_only_if_turned_on() {
    let mut h = in_general();
    let rules = r#"{"providers": {"all": {"urlPattern": ".*", "rules": ["utm_source"]}}}"#;
    h.change(|state| {
        state
            .links
            .loaded(crate::links::parse_rules(rules).unwrap())
    });
    let link = "https://a.example/?utm_source=x";
    let sent = |h: &mut Harness, count: usize| {
        h.change(|state| state.composer_field().insert(link));
        h.change(|state| state.send());
        h.frames_until(|rt| posted(rt, "POST", "/channels/2101/messages").len() == count);
        posted(&h.rt, "POST", "/channels/2101/messages").remove(count - 1)["content"].clone()
    };
    assert_eq!(sent(&mut h, 1), link);
    set(&mut h, "settings-messages", "clean-links");
    assert_eq!(sent(&mut h, 2), "https://a.example/");
}

#[test]
fn who_reacted_asks_only_when_turned_on() {
    let mut h = in_general();
    let asked = |h: &Harness| {
        let state = &h.state();
        let requests = state.backend.replay.as_ref().unwrap().requests();
        requests
            .iter()
            .filter(|request| request.method == "GET" && request.path.contains("/reactions/"))
            .count()
    };
    assert_eq!(asked(&h), 0);
    set(&mut h, "settings-appearance", "who-reacted");
    h.frames_until(|rt| rt.find("reactor-3005-0-1003").is_some());
    h.frames_until(|rt| rt.find("reactor-3005-1-1000").is_some());
    assert_eq!(asked(&h), 2);
    h.click("reactor-3005-0-1001");
    h.frames_until(|rt| rt.state.client().unwrap().snapshot.profile.is_some());
}

#[test]
fn member_counts_show_above_the_list() {
    let mut h = in_general();
    h.frames_until(|rt| rt.find("member-1001").is_some());
    assert!(h.rt.find("member-counts").is_none());
    set(&mut h, "settings-appearance", "member-counts");
    assert!(h.rt.find("member-counts").is_some());
    let counts = client(&h).snapshot.member_counts.unwrap();
    assert_eq!((counts.online, counts.total), (4, 5));
}

#[test]
fn a_preview_shows_once_its_image_has_loaded() {
    const PIXEL: [u8; 35] =
        *b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";
    let mut h = in_general();
    h.change(|state| state.stage_image(PIXEL.to_vec()));
    let ready = (0..200).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        h.change(|state| state.previews_ready())
    });
    assert!(ready);
    assert!(!h.change(|state| state.previews_ready()));
}

#[test]
fn the_channel_list_can_be_dragged_wider_and_put_back() {
    fn drag(h: &mut Harness, to: f32) {
        let (x, y) = h.rt.find("sidebar-grip").unwrap();
        h.rt.pointer_down(x, y);
        h.rt.pointer_move(to, y);
        h.rt.pointer_up(to, y);
        h.rt.frame(0.5);
    }
    let mut h = in_general();
    h.rt.set_viewport((1200.0, 300.0), 1.0);
    h.rt.frame(0.5);
    let (usual, _) = h.rt.find("sidebar-grip").unwrap();
    drag(&mut h, usual + 60.0);
    assert_eq!(h.state().settings.sidebar_width, SIDEBAR_WIDTH + 60);
    drag(&mut h, 10.0);
    assert_eq!(h.state().settings.sidebar_width, 180);
    h.click("sidebar-grip");
    h.click("sidebar-grip");
    h.rt.frame(0.5);
    assert_eq!(h.state().settings.sidebar_width, SIDEBAR_WIDTH);
}

#[test]
fn times_follow_the_system_until_you_choose() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("composer-box").is_some());
    let times = |h: &Harness| -> Vec<String> {
        let channel = h.state().client().unwrap().snapshot.channel.clone();
        let messages = channel.unwrap().messages;
        messages
            .into_iter()
            .map(|message| message.time.clock)
            .collect()
    };
    let halved = |h: &Harness| times(h).iter().all(|time| time.ends_with('M'));
    assert!(!times(&h).is_empty());
    assert!(!halved(&h));

    h.rt.set_system_hour_cycle(rune::HourCycle::H12);
    h.rt.frame(0.0);
    h.frames_until(|rt| {
        let state = &rt.state;
        state.system_hours.get().is_12_hour()
    });
    h.rt.frame(0.0);
    assert!(halved(&h), "{:?}", times(&h));

    h.change(|state| state.show_settings(Some(SettingsPage::Appearance)));
    h.rt.frame(0.0);
    h.click("time-24");
    h.rt.frame(0.0);
    assert!(!halved(&h));
    h.click("time-system");
    h.rt.frame(0.0);
    assert!(halved(&h));
}
