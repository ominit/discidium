use rune::{Chord, KeyPlatform};

use super::*;
use crate::state::shortcuts::SWITCHER;

fn press(h: &mut Harness, key: Key, mods: Mods) {
    h.rt.key(KeyEvent { key, mods });
    h.rt.frame(0.0);
}

fn page(h: &mut Harness) {
    h.change(|state| state.show_settings(Some(SettingsPage::Account)));
    h.click("settings-shortcuts");
}

#[test]
fn recording_rejects_conflicts_and_escape_cancels_without_closing_settings() {
    let mut h = in_general();
    h.change(|s| {
        s.change_settings(|settings| {
            settings.voice.push_to_talk = true;
            settings.voice.talk_key = "f8".into();
        })
    });
    page(&mut h);
    h.click("shortcut-switcher");
    press(&mut h, Key::Command('m'), Mods::CMD | Mods::SHIFT);
    assert!(!h.state().settings.voice.muted);
    assert!(
        h.texts()
            .iter()
            .any(|s| s.contains("assigned to Toggle mute"))
    );
    press(&mut h, Key::Function(8), Mods::NONE);
    assert!(
        h.texts()
            .iter()
            .any(|s| s.contains("assigned to Push to talk"))
    );
    press(&mut h, Key::Escape, Mods::NONE);
    let client = h.state().client().unwrap();
    assert_eq!(client.settings, Some(SettingsPage::Shortcuts));
    assert!(client.shortcut_capture.is_none());
    assert!(!h.state().settings.shortcuts.customized());
}

#[test]
fn rebind_survives_restart_and_reset_restores_the_switcher_in_the_composer() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::at(temp.path().join("settings.json"));
    let mut h = in_general();
    h.change(|s| s.backend.settings = store.clone());
    page(&mut h);
    h.click("shortcut-switcher");
    press(&mut h, Key::Function(6), Mods::NONE);
    assert_eq!(
        store.load().shortcuts.chord(SWITCHER),
        Chord::parse("f6").unwrap()
    );
    let mut h = h.restart();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("composer").is_some());
    h.click("composer");
    press(&mut h, Key::Command('k'), Mods::CMD);
    assert!(h.rt.find("switcher-input").is_none());
    press(&mut h, Key::Function(6), Mods::NONE);
    assert!(h.rt.find("switcher-input").is_some());
    assert!(h.texts().iter().any(|s| s.contains("Press F6")));
    press(&mut h, Key::Escape, Mods::NONE);
    page(&mut h);
    h.click("reset-shortcuts");
    assert!(!store.load().shortcuts.customized());
    h.click("close-settings");
    h.click("composer");
    press(&mut h, Key::Function(6), Mods::NONE);
    assert!(h.rt.find("switcher-input").is_none());
    press(&mut h, Key::Command('k'), Mods::CMD);
    assert!(h.rt.find("switcher-input").is_some());
}

#[test]
fn typing_and_select_all_go_to_the_editor_before_app_bindings() {
    let mut h = in_general();
    page(&mut h);
    h.click("shortcut-switcher");
    press(&mut h, Key::Text("k".into()), Mods::NONE);
    h.click("shortcut-back");
    press(&mut h, Key::Command('a'), Mods::CMD);
    assert_eq!(
        h.state()
            .settings
            .shortcuts
            .conflict(Chord::parse("mod+a").unwrap()),
        Some("Go back")
    );
    h.click("close-settings");
    h.click("composer");
    press(&mut h, Key::Text("k".into()), Mods::NONE);
    press(&mut h, Key::Command('a'), Mods::CMD);
    press(&mut h, Key::Text("new draft".into()), Mods::NONE);
    assert_eq!(h.state().client().unwrap().composer.text, "new draft");
    assert!(h.rt.find("switcher-input").is_none());
    press(&mut h, Key::Command('m'), Mods::CMD | Mods::SHIFT);
    assert!(h.state().settings.voice.muted);
    press(&mut h, Key::Command('d'), Mods::CMD | Mods::SHIFT);
    assert!(h.state().settings.voice.deafened);
}

#[test]
fn history_keys_follow_the_platform_and_browser_keys_survive_rebinding() {
    let mut h = in_general();
    let channel = |h: &Harness| h.state().client().unwrap().channel;
    let first = Some(ChannelId::new(2101));
    let second = Some(ChannelId::new(2102));
    h.click("channel-2102");
    h.click("composer");
    press(&mut h, Key::Left, Mods::ALT);
    assert_eq!(channel(&h), first);
    h.click("composer");
    press(&mut h, Key::Right, Mods::ALT);
    assert_eq!(channel(&h), second);
    h.rt.set_key_platform(KeyPlatform::Mac);
    h.click("composer");
    press(&mut h, Key::Text("two words".into()), Mods::NONE);
    press(&mut h, Key::Left, Mods::ALT);
    assert_eq!(channel(&h), second);
    press(&mut h, Key::Command('['), Mods::CMD);
    assert_eq!(channel(&h), first);
    press(&mut h, Key::Command(']'), Mods::CMD);
    assert_eq!(channel(&h), second);
    h.rt.set_key_platform(KeyPlatform::current());
    page(&mut h);
    h.click("shortcut-back");
    press(&mut h, Key::Function(7), Mods::NONE);
    h.click("close-settings");
    press(&mut h, Key::Function(7), Mods::NONE);
    assert_eq!(channel(&h), first);
    press(&mut h, Key::BrowserForward, Mods::NONE);
    assert_eq!(channel(&h), second);
    press(&mut h, Key::BrowserBack, Mods::NONE);
    assert_eq!(channel(&h), first);
}
