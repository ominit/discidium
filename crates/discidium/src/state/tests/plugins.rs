use std::path::Path;

use discidium_clean_links::CleanLinks;
use tempfile::TempDir;

use super::*;
use crate::plugins::{CLEAN_LINKS, WHO_REACTED};

const QUOTE: &str = "plugins/quote";

fn with_folder(fill: impl FnOnce(&Path)) -> (Harness, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    fill(&dir.path().join("plugins"));
    let store = Store::at(dir.path().join("settings.json"));
    let mut h = Harness::build_with(Recording::demo(), None, None, store, Pictures::Off);
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    (h, dir)
}

const QUOTING: &str = r#"
import discidium.{InsertText, MessageTools}
import discidium/settings
import discidium/ui

pub fn main() {
  discidium.plugin()
  |> discidium.add_to_message(MessageTools, fn(options, message) {
    let credit = case settings.is_on(options, "credit") {
      True -> "> -# " <> message.author.name <> "\n"
      False -> ""
    }
    [ui.button("Quote", InsertText("> " <> message.text <> "\n" <> credit))]
  })
}
"#;

fn with_quote() -> (Harness, TempDir) {
    with_folder(|plugins| {
        let folder = plugins.join("quote");
        write_plugin(&folder, "messages composer", QUOTING);
        let manifest = json!({
            "api": 1,
            "name": "Quote",
            "description": "Quotes.",
            "reach": ["messages", "composer"],
            "settings": [
                {"key": "credit", "label": "Add who wrote it", "type": "toggle", "default": true},
            ],
        });
        std::fs::write(folder.join("plugin.json"), manifest.to_string()).unwrap();
    })
}

fn with_script(reach: &str, main: &str) -> (Harness, TempDir) {
    with_folder(|plugins| write_plugin(&plugins.join("test"), reach, main))
}

fn write_plugin(folder: &Path, reach: &str, main: &str) {
    std::fs::create_dir_all(folder.join("src")).unwrap();
    let manifest = json!({
        "api": 1,
        "name": "Test",
        "description": "Tests.",
        "reach": reach.split(' ').collect::<Vec<_>>(),
    });
    std::fs::write(folder.join("plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(folder.join("src/main.gleam"), main).unwrap();
}

fn open_plugins(h: &mut Harness) {
    h.click("open-settings");
    h.click("settings-plugins");
}

fn turn_on(h: &mut Harness, id: &str) {
    h.frames_until(|rt| {
        rt.state
            .plugins
            .entries()
            .iter()
            .any(|entry| entry.id == id)
    });
    open_plugins(h);
    h.click(id);
    h.click("close-settings");
}

fn problem(state: &State, id: &str) -> Option<String> {
    let mut entries = state.plugins.entries().iter();
    entries.find(|entry| entry.id == id)?.problem.clone()
}

fn sent(h: &Harness) -> Vec<serde_json::Value> {
    posted(&h.rt, "POST", "/channels/2101/messages")
        .into_iter()
        .map(|message| message["content"].clone())
        .collect()
}

fn send(h: &mut Harness, text: &str) {
    h.change(|state| state.composer_field().insert(text));
    h.change(|state| state.send());
}

#[test]
fn the_plugins_page_turns_plugins_on_and_shows_their_settings() {
    let mut h = in_general();
    open_plugins(&mut h);
    h.click(DND_IDLE);
    assert!(h.state().plugins.status_setter().is_some());
    assert!(h.rt.find("dnd-idle-after").is_none());
    h.click("dnd-idle-options");
    h.click("dnd-idle-after");
    h.click("dnd-idle-phone");
    let values = &h.state().settings.plugins[DND_IDLE].values;
    assert_eq!(values["after"], "15");
    assert_eq!(values["phone"], false);
    h.click("clean-links-options");
    h.click("clean-links-keep");
    h.rt.key(KeyEvent {
        key: Key::Text("a.example".into()),
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    let values = &h.state().settings.plugins[CLEAN_LINKS].values;
    assert_eq!(values["keep"], "a.example");
    h.click("close-settings");
    assert!(h.rt.find("settings").is_none());
}

#[test]
fn dnd_idle_takes_over_the_status_and_gives_it_back() {
    let mut h = in_general();
    let statuses = |state: &State| -> Vec<serde_json::Value> {
        let sent = state.backend.replay.as_ref().unwrap().sent();
        let presences = sent.into_iter().filter(|payload| payload["op"] == 3);
        presences
            .map(|payload| payload["d"]["status"].clone())
            .collect()
    };
    turn_on(&mut h, DND_IDLE);
    h.frames_until(|rt| statuses(&rt.state).last() == Some(&json!("dnd")));
    assert!(h.state().plugins.silences_notifications());
    let before = statuses(h.state()).len();
    turn_on(&mut h, DND_IDLE);
    h.frames_until(|rt| statuses(&rt.state).len() > before);
    assert_eq!(statuses(h.state()).last(), Some(&json!("online")));
    let shown = h.state().client().unwrap().session.presence();
    assert_eq!(shown.status, discidium_core::model::Status::Online);
    assert!(!h.state().plugins.silences_notifications());
}

#[test]
fn dnd_idle_follows_input_in_other_apps_without_touching_discidium() {
    let mut h = in_general();
    let status = |rt: &Runtime<State>| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .sent()
            .into_iter()
            .rev()
            .find(|payload| payload["op"] == 3)
            .map(|payload| payload["d"]["status"].clone())
    };
    h.change(|s| {
        s.last_input = None;
        s.backend.activity = Activity::sampled(Instant::now(), Duration::from_secs(3));
    });
    turn_on(&mut h, DND_IDLE);
    h.frames_until(|rt| status(rt) == Some(json!("dnd")));
    h.change(|s| s.backend.activity = Activity::sampled(Instant::now(), Duration::from_mins(11)));
    h.frames_until(|rt| status(rt) == Some(json!("idle")));
    h.change(|s| s.backend.activity = Activity::sampled(Instant::now(), Duration::from_secs(1)));
    h.frames_until(|rt| status(rt) == Some(json!("dnd")));
}

#[test]
fn links_are_cleaned_when_sending_only_if_turned_on() {
    let mut h = in_general();
    let rules = r#"{"providers": {"all": {"urlPattern": ".*", "rules": ["utm_source"]}}}"#;
    h.change(|state| {
        let plugin = CleanLinks::with_rules(rules).unwrap();
        state.plugins = Plugins::new(
            [(CLEAN_LINKS, Arc::new(plugin) as _)],
            None,
            Arc::new(|_| {}),
        );
    });
    let link = "https://a.example/?utm_source=x";
    send(&mut h, link);
    h.frames_until(|rt| posted(rt, "POST", "/channels/2101/messages").len() == 1);
    turn_on(&mut h, CLEAN_LINKS);
    send(&mut h, link);
    h.frames_until(|rt| posted(rt, "POST", "/channels/2101/messages").len() == 2);
    assert_eq!(sent(&h), [link, "https://a.example/"]);
}

#[test]
fn who_reacted_asks_only_when_turned_on() {
    let mut h = in_general();
    let asked = |h: &Harness| {
        let requests = h.state().backend.replay.as_ref().unwrap().requests();
        requests
            .iter()
            .filter(|request| request.method == "GET" && request.path.contains("/reactions/"))
            .count()
    };
    assert_eq!(asked(&h), 0);
    turn_on(&mut h, WHO_REACTED);
    h.frames_until(|rt| rt.find("person-3005-0-1003").is_some());
    h.frames_until(|rt| rt.find("person-3005-1-1000").is_some());
    assert_eq!(asked(&h), 2);
    h.change(|state| state.set_plugin_value(WHO_REACTED, "show", json!("1")));
    h.frames_until(|rt| rt.find("person-3005-0-1003").is_none());
    assert!(h.rt.find("person-3005-0-1001").is_some());
    h.click("person-3005-0-1001");
    h.frames_until(|rt| rt.state.client().unwrap().snapshot.profile.is_some());
}

#[test]
fn an_outside_plugin_adds_a_button_and_a_setting() {
    let (mut h, _dir) = with_quote();
    let button = "plugins/quote-3005-message-tools:3005#0";
    let quoted = |state: &State| {
        let composer = &state.client().unwrap().composer.text;
        composer.contains("> ").then(|| composer.clone())
    };
    assert!(h.rt.find(button).is_none());
    turn_on(&mut h, QUOTE);
    h.frames_until(|rt| rt.find(button).is_some());
    h.click(button);
    h.frames_until(|rt| quoted(&rt.state).is_some());
    let with_credit = quoted(h.state()).unwrap();
    assert!(with_credit.contains("> -# "), "{with_credit}");
    assert!(with_credit.contains("@You"), "{with_credit}");
    let composer = &h.state().client().unwrap().composer;
    assert!(completion::expand_pills(composer).starts_with("> <@1000>"));

    h.change(|state| state.composer_field().clear());
    open_plugins(&mut h);
    h.click("plugins/quote-options");
    h.click("plugins/quote-credit");
    h.click("close-settings");
    h.right_click("msg-3005");
    h.click("plugins/quote-menu-3005-message-tools:3005#0");
    assert!(h.state().client().unwrap().menu.is_none());
    h.frames_until(|rt| quoted(&rt.state).is_some());
    let without = quoted(h.state()).unwrap();
    assert!(!without.contains("-# "), "{without}");

    turn_on(&mut h, QUOTE);
    h.rt.frame(0.0);
    assert!(h.rt.find(button).is_none());
}

#[test]
fn an_outside_plugin_changes_what_is_sent_and_what_is_read() {
    let (mut h, _dir) = with_script(
        "messages outgoing",
        r#"
import discidium.{MessageText, Send, Stop}
import discidium/id
import discidium/ui

pub fn main() {
  discidium.plugin()
  |> discidium.on_send(fn(_, draft) {
    case draft.text {
      "no" -> Stop("you said no")
      text -> Send(text <> "!")
    }
  })
  |> discidium.replace_in_message(MessageText, fn(_, message) {
    case id.to_string(message.id) {
      "3005" -> [ui.markdown("**read** on <t:1796164200:d>")]
      _ -> []
    }
  })
}
        "#,
    );
    turn_on(&mut h, "plugins/test");
    let today = h.state().client().unwrap().today();
    let read = format!("read on {}", today.tag("1796164200:d").unwrap().text);
    h.frames_until(|rt| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some(read.as_str()))
    });
    send(&mut h, "hello");
    h.frames_until(|rt| !posted(rt, "POST", "/channels/2101/messages").is_empty());
    assert_eq!(sent(&h), ["hello!"]);
    send(&mut h, "no");
    let refused = "Not sent: blocked by the Test plugin: you said no";
    h.frames_until(|rt| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some(refused))
    });
    assert_eq!(sent(&h).len(), 1);
}

#[test]
fn a_plugin_that_hangs_is_stopped_and_can_start_again() {
    let (mut h, _dir) = with_script(
        "messages",
        r#"
import discidium
import discidium/ui

pub fn main() {
  discidium.remembering(start: fn(_) { #(1, []) }, update: fn(state, _: Nil) {
    #(loop(state), [])
  })
  |> discidium.add_to_composer(fn(_) { [ui.button("Hang", Nil)] })
}

fn loop(n: Int) -> Int {
  loop(n + 1)
}
        "#,
    );
    let id = "plugins/test";
    let button = "plugins/test-composer-composer-tools#0";
    turn_on(&mut h, id);
    h.frames_until(|rt| rt.find(button).is_some());
    h.click(button);
    let clicked = Instant::now();
    h.rt.frame(0.0);
    assert!(clicked.elapsed() < Duration::from_secs(1));
    h.frames_until(|rt| problem(&rt.state, id).is_some());
    h.rt.frame(0.0);
    assert!(h.rt.find(button).is_none());
    let notice = h.state().client().unwrap().notice.clone().unwrap();
    assert!(notice.contains("The Test plugin stopped"), "{notice}");
    send(&mut h, "still here");
    h.frames_until(|rt| !posted(rt, "POST", "/channels/2101/messages").is_empty());

    open_plugins(&mut h);
    h.click("plugins/test-again");
    h.click("close-settings");
    h.frames_until(|rt| rt.find(button).is_some());
    assert_eq!(problem(h.state(), id), None);
}

#[test]
fn saving_a_file_reloads_the_plugin_when_the_window_is_focused() {
    let shows = |label: &str| {
        format!(
            "import discidium
import discidium/ui

pub fn main() {{
  discidium.plugin()
  |> discidium.add_to_composer(fn(_) {{ [ui.text(\"{label}\")] }})
}}
"
        )
    };
    let (mut h, dir) = with_script("messages", &shows("before"));
    let says = |rt: &mut Runtime<State>, wanted: &str| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some(wanted))
    };
    turn_on(&mut h, "plugins/test");
    h.frames_until(|rt| says(rt, "before"));
    let folder = dir.path().join("plugins/test");
    write_plugin(&folder, "messages", &shows("afterwards"));
    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| says(rt, "afterwards"));
    assert!(!says(&mut h.rt, "before"));

    std::fs::write(folder.join("plugin.json"), "{").unwrap();
    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| !rt.state.plugins.broken().is_empty());
    assert!(
        h.state()
            .plugins
            .entries()
            .iter()
            .all(|entry| !entry.is_outside())
    );
    std::fs::remove_dir_all(&folder).unwrap();
    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| rt.state.plugins.broken().is_empty());
}

#[test]
fn a_mistake_in_the_code_shows_on_the_card() {
    let (mut h, dir) = with_script("messages", "import discidium\n\npub fn main() {\n  1\n");
    turn_on(&mut h, "plugins/test");
    h.frames_until(|rt| problem(&rt.state, "plugins/test").is_some());
    let shown = problem(h.state(), "plugins/test").unwrap();
    assert!(shown.starts_with("error: Syntax error"), "{shown}");
    assert!(shown.contains("src/main.gleam:"), "{shown}");
    let notice = h.state().client().unwrap().notice.clone().unwrap();
    assert!(notice.contains("couldn't start"), "{notice}");
    open_plugins(&mut h);
    let card = h.texts();
    assert!(
        card.iter()
            .any(|text| text.starts_with("error: Syntax error"))
    );
    let fixed = "import discidium\n\npub fn main() {\n  discidium.plugin()\n}\n";
    write_plugin(&dir.path().join("plugins/test"), "messages", fixed);
    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| rt.state.client().unwrap().notice.is_none());
    assert_eq!(problem(h.state(), "plugins/test"), None);
}

const SHOUTING: &str = r#"
import discidium.{Send}
import discidium/ui

pub fn main() {
  discidium.remembering(start: fn(_) { #(1, []) }, update: fn(state, _: Nil) {
    #(loop(state), [])
  })
  |> discidium.add_to_composer(fn(_) { [ui.button("Hang", Nil)] })
  |> discidium.on_send(fn(_, draft) { Send(draft.text <> "!") })
}

fn loop(n: Int) -> Int {
  loop(n + 1)
}
"#;

const TEST: &str = "plugins/test";

fn not_sent(h: &mut Harness, count: usize) {
    h.frames_until(|rt| {
        rt.elements()
            .iter()
            .filter_map(|element| element.text.as_deref())
            .filter(|text| text.starts_with("Not sent: blocked by the"))
            .count()
            == count
    });
}

fn sent_in_all(h: &mut Harness, count: usize) {
    h.frames_until(|rt| posted(rt, "POST", "/channels/2101/messages").len() == count);
}

#[test]
fn messages_wait_for_a_stopped_plugin_only_when_asked_to() {
    let (mut h, _dir) = with_script("messages outgoing", SHOUTING);
    let button = "plugins/test-composer-composer-tools#0";
    turn_on(&mut h, TEST);
    open_plugins(&mut h);
    h.click("plugins/test-options");
    h.click("plugins/test-hold");
    h.click("close-settings");
    h.frames_until(|rt| rt.find(button).is_some());
    send(&mut h, "one");
    sent_in_all(&mut h, 1);

    h.click(button);
    h.frames_until(|rt| problem(&rt.state, TEST).is_some());
    let notice = h.state().client().unwrap().notice.clone().unwrap();
    assert!(notice.contains("on hold"), "{notice}");
    send(&mut h, "two");
    not_sent(&mut h, 1);
    assert_eq!(sent(&h), ["one!"]);

    h.change(|state| state.start_plugin_again(TEST));
    send(&mut h, "three");
    sent_in_all(&mut h, 2);
    h.frames_until(|rt| rt.find(button).is_some());
    h.click(button);
    h.frames_until(|rt| problem(&rt.state, TEST).is_some());
    h.change(|state| state.toggle_plugin_hold(TEST));
    send(&mut h, "four");
    sent_in_all(&mut h, 3);
    assert_eq!(sent(&h), ["one!", "three!", "four"]);
}

#[test]
fn messages_wait_for_a_plugin_that_no_longer_loads() {
    let (mut h, dir) = with_script("messages outgoing", SHOUTING);
    turn_on(&mut h, TEST);
    h.change(|state| state.toggle_plugin_hold(TEST));
    let folder = dir.path().join("plugins/test");
    std::fs::write(folder.join("plugin.json"), r#"{"api": 9}"#).unwrap();
    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| !rt.state.plugins.broken().is_empty());
    send(&mut h, "one");
    not_sent(&mut h, 1);

    open_plugins(&mut h);
    assert!(h.texts().iter().any(|text| text.contains("on hold")));
    h.click(TEST);
    assert!(h.rt.find(TEST).is_none());
    h.click("close-settings");
    send(&mut h, "two");
    sent_in_all(&mut h, 1);

    h.change(|state| state.toggle_plugin(TEST));
    send(&mut h, "three");
    not_sent(&mut h, 2);
    std::fs::remove_dir_all(&folder).unwrap();
    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| rt.state.plugins.broken().is_empty());
    send(&mut h, "four");
    sent_in_all(&mut h, 2);
    assert_eq!(sent(&h), ["two", "four"]);
}

#[test]
fn messages_wait_until_the_plugins_folder_was_looked_through() {
    let held = |looked: bool| {
        let mut plugins = Plugins::new([], Some("plugins".into()), Arc::new(|_| {}));
        let saved = crate::plugins::Saved {
            on: true,
            hold: true,
            ..Default::default()
        };
        let saved = std::collections::BTreeMap::from([(TEST.to_owned(), saved)]);
        plugins.apply(&saved);
        if looked {
            plugins.found(Vec::new(), &saved);
        }
        plugins.holds(TEST)
    };
    assert!(held(false));
    assert!(!held(true));
}

#[test]
fn a_plugin_that_cannot_start_is_mentioned_once_and_after_logging_in() {
    let (mut h, dir) = with_script("messages", SHOUTING);
    turn_on(&mut h, TEST);
    let manifest = dir.path().join("plugins/test/plugin.json");
    let fine = std::fs::read(&manifest).unwrap();
    let notice = |h: &Harness| h.state().client().unwrap().notice.clone();
    std::fs::write(&manifest, r#"{"api": 9}"#).unwrap();
    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| !rt.state.plugins.broken().is_empty());
    assert!(notice(&h).unwrap().contains("test plugin couldn't start"));
    h.change(|state| state.dismiss_notice());
    let looked = |state: &State| !state.looking_for_plugins;
    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| looked(&rt.state));
    assert_eq!(notice(&h), None);

    h.change(|state| state.show_login(None));
    h.change(|state| state.toggle_plugin(TEST));
    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| looked(&rt.state));
    h.change(|state| state.toggle_plugin(TEST));
    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| looked(&rt.state));
    h.change(|state| state.sign_in(AccountKind::User, "replay".to_owned()));
    h.frames_until(|rt| rt.state.client().is_some());
    assert!(notice(&h).unwrap().contains("test plugin couldn't start"));
    std::fs::write(&manifest, fine).unwrap();
    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| rt.state.plugins.broken().is_empty());
    assert_eq!(notice(&h), None);
}
