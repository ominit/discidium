use discidium_outside::Warning;
use discidium_update::{Release, Status as Update};

use super::*;

fn ready() -> Update {
    let release = |version: &str, change: &str| Release {
        version: version.to_owned(),
        published_ms: Some(unix_ms() - 2 * 3_600_000),
        changes: vec![change.to_owned()],
    };
    Update::Ready {
        version: "0.1.8".to_owned(),
        news: vec![
            release("0.1.8", "Fix calls on Macs"),
            release("0.1.7", "Add polls"),
        ],
    }
}

fn shows(h: &Harness, wanted: &str) -> bool {
    h.texts().iter().any(|text| text.contains(wanted))
}

#[test]
fn the_button_shows_up_only_when_there_is_an_update() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    assert!(h.rt.find("update").is_none());
    h.change(|state| state.updating.show(ready()));
    h.click("update");
    h.frames_until(|rt| rt.find("restart-to-update").is_some());
    for wanted in [
        "0.1.8",
        "Fix calls on Macs",
        "0.1.7",
        "Add polls",
        "2 hours ago",
    ] {
        assert!(shows(&h, wanted), "{wanted}");
    }
    h.rt.update(|state, _tx| {
        state.updating.show(Update::Current);
    });
    h.frames_until(|rt| rt.find("update-menu").is_none());
    assert!(h.rt.find("update").is_none());
}

#[test]
fn escape_closes_the_update_menu() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.change(|state| state.updating.show(ready()));
    h.click("update");
    h.frames_until(|rt| rt.find("update-menu").is_some());
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.frames_until(|rt| rt.find("update-menu").is_none());
}

#[test]
fn the_button_opens_over_the_settings_and_closes_when_pressed_again() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.change(|state| state.updating.show(ready()));
    h.change(|state| state.show_settings(Some(SettingsPage::Account)));
    h.click("update");
    h.frames_until(|rt| rt.find("restart-to-update").is_some());
    h.click("update");
    h.frames_until(|rt| rt.find("update-menu").is_none());
    let mut left = 30;
    h.frames_until(|_| {
        left -= 1;
        left == 0
    });
    assert!(h.rt.find("update-menu").is_none());
    assert!(h.rt.state.client().unwrap().settings.is_some());
}

#[test]
fn an_update_can_be_installed_without_logging_in() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.change(|state| state.show_login(Some("Discord said no".to_owned())));
    h.change(|state| state.updating.show(ready()));
    h.frames_until(|rt| rt.find("restart-to-update").is_some());
}

#[test]
fn a_failed_update_explains_itself() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.change(|state| {
        state
            .updating
            .show(Update::Failed("the disk is full".to_owned()))
    });
    h.click("update");
    h.frames_until(|rt| rt.find("restart-to-update").is_some());
    assert!(shows(&h, "the disk is full"));
    assert!(shows(&h, "Try again"));
}

#[test]
fn an_update_that_has_to_be_downloaded_by_hand_never_mentions_restarting() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.change(|state| {
        state.updating.show(Update::Elsewhere {
            version: "0.1.8".to_owned(),
            news: vec![Release {
                version: "0.1.8".to_owned(),
                changes: vec!["Fix calls on Macs".to_owned()],
                ..Release::default()
            }],
        })
    });
    h.click("update");
    h.frames_until(|rt| rt.find("download-update").is_some());
    assert!(shows(&h, "Fix calls on Macs"));
    assert!(h.rt.find("restart-to-update").is_none());
}

#[test]
fn plugins_the_update_breaks_are_named_before_restarting() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.change(|state| state.updating.show(ready()));
    h.click("update");
    h.frames_until(|rt| rt.find("restart-to-update").is_some());
    let warn = |h: &mut Harness, check: u64| {
        h.change(|state| {
            let warning = Warning {
                plugin: "Quote".to_owned(),
                trouble: "Incompatible".to_owned(),
            };
            let warnings = Inbox::PluginWarnings(check, vec![warning]);
            state.inbox_tx.send(warnings).unwrap();
        });
        h.rt.frame(0.0);
    };
    warn(&mut h, 0);
    assert!(!shows(&h, "Incompatible"));
    assert!(h.rt.find("update-breaks-plugins").is_none());
    warn(&mut h, 1);
    assert!(shows(&h, "Quote"));
    assert!(shows(&h, "Incompatible"));
    assert!(h.rt.find("update-breaks-plugins").is_some());
    assert!(h.rt.find("restart-to-update").is_some());
}

#[test]
fn pointing_at_the_button_shows_the_news_and_pressing_it_adds_the_restart() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.change(|state| state.updating.show(ready()));
    h.point_at("update");
    h.frames_until(|rt| rt.find("update-menu").is_some());
    assert!(shows(&h, "Fix calls on Macs"));
    assert!(h.rt.find("restart-to-update").is_none());
    h.point_at("open-mentions");
    h.frames_until(|rt| rt.find("update-menu").is_none());
    h.point_at("update");
    h.frames_until(|rt| rt.find("update-menu").is_some());
    h.click("update");
    h.frames_until(|rt| rt.find("restart-to-update").is_some());
    h.point_at("open-mentions");
    h.frames_until(|rt| rt.find("restart-to-update").is_some());
    h.click("update");
    h.frames_until(|rt| rt.find("update-menu").is_none());
}
