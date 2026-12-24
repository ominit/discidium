use discidium_update::Status as Update;

use super::*;

const LOUNGE: ChannelId = ChannelId::new(2201);

fn ready() -> Update {
    Update::Ready {
        version: "0.1.8".to_owned(),
        changes: vec!["Fix calls on Macs".to_owned()],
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
    assert!(shows(&h, "Discidium 0.1.8 is ready"));
    assert!(shows(&h, "Fix calls on Macs"));
    assert!(!shows(&h, "will be lost"));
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
fn unsent_messages_are_pointed_out_before_restarting() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.change(|state| state.client_mut().unwrap().composer = TextEdit::new("half a thought"));
    h.change(|state| state.updating.show(ready()));
    h.click("update");
    h.frames_until(|rt| rt.find("unsent-warning").is_some());
}

#[test]
fn a_call_is_never_interrupted() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.click("channel-2201");
    h.frames_until(|rt| {
        let call = rt.state.call_here();
        call.is_some_and(|call| call.channel == LOUNGE)
    });
    h.change(|state| state.updating.show(ready()));
    h.click("update");
    h.frames_until(|rt| rt.find("after-call").is_some());
    assert!(h.rt.find("restart-to-update").is_none());
    h.change(|state| state.leave_voice());
    h.frames_until(|rt| rt.find("restart-to-update").is_some());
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
            changes: vec!["Fix calls on Macs".to_owned()],
        })
    });
    h.click("update");
    h.frames_until(|rt| rt.find("download-update").is_some());
    assert!(shows(&h, "Fix calls on Macs"));
    assert!(h.rt.find("restart-to-update").is_none());
}
