use super::*;
use crate::state::pictures::PictureFor;
use crate::state::profile_edit::Field;

const PIXEL: &[u8] = b"\x89PNG\r\n\x1a\nrest";

fn opened() -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("open-settings");
    h.click("settings-profile");
    h.frames_until(|rt| {
        let client = rt.state.client().unwrap();
        let cache = client.session.cache();
        let me = cache.me().unwrap().id;
        cache.profile(me, None).is_some()
    });
    h.rt.frame(0.0);
    h
}

fn shown(h: &Harness, key: &str) -> Option<String> {
    let mut elements = h.rt.elements().into_iter();
    elements
        .find(|element| element.key.as_deref() == Some(key))?
        .text
}

fn write(h: &mut Harness, field: Field, text: &str) {
    h.change(|state| *state.profile_field(field) = TextEdit::new(text));
    h.rt.frame(0.0);
}

#[test]
fn the_preview_follows_what_you_write_and_saving_sends_only_that() {
    let mut h = opened();
    assert!(h.rt.find("profile-save").is_none());
    write(&mut h, Field::Name, "Captain");
    write(&mut h, Field::Pronouns, "she/her");
    assert_eq!(shown(&h, "preview-name").as_deref(), Some("Captain"));
    assert_eq!(
        shown(&h, "preview-username").as_deref(),
        Some("you (she/her)")
    );
    h.click("profile-save");
    h.frames_until(|rt| !posted(rt, "PATCH", "/users/@me/profile").is_empty());
    assert_eq!(
        posted(&h.rt, "PATCH", "/users/@me"),
        [json!({"global_name": "Captain"})]
    );
    assert_eq!(
        posted(&h.rt, "PATCH", "/users/@me/profile"),
        [json!({"pronouns": "she/her"})]
    );
    h.frames_until(|rt| {
        let edit = rt.state.client().unwrap().profile_edit.as_ref();
        edit.is_some_and(|edit| !edit.saving && !edit.is_changed())
    });
    assert_eq!(shown(&h, "preview-name").as_deref(), Some("Captain"));
}

#[test]
fn a_chosen_picture_waits_until_it_is_saved() {
    let mut h = opened();
    let dir = tempfile::tempdir().unwrap();
    let (good, bad) = (dir.path().join("a.png"), dir.path().join("b.png"));
    std::fs::write(&good, PIXEL).unwrap();
    std::fs::write(&bad, "not a picture").unwrap();
    h.change(|state| state.read_picture(PictureFor::Avatar, bad));
    h.frames_until(|rt| rt.state.client().unwrap().notice.is_some());
    assert!(h.rt.find("profile-save").is_none());
    h.change(|state| state.read_picture(PictureFor::Avatar, good));
    h.frames_until(|rt| rt.find("profile-save").is_some());
    assert!(posted(&h.rt, "PATCH", "/users/@me").is_empty());
    h.click("profile-reset");
    h.rt.frame(0.0);
    assert!(h.rt.find("profile-save").is_none());
}

#[test]
fn one_server_can_have_its_own_pronouns_without_nitro() {
    let mut h = opened();
    h.click("profile-place-2000");
    h.rt.frame(0.0);
    assert!(h.rt.find("profile-name").is_none());
    assert!(h.rt.find("avatar-change").is_none());
    assert!(h.rt.find("profile-about").is_none());
    write(&mut h, Field::Pronouns, "it/its");
    h.click("profile-save");
    let path = "/guilds/2000/profile/@me";
    h.frames_until(|rt| !posted(rt, "PATCH", path).is_empty());
    assert_eq!(
        posted(&h.rt, "PATCH", path),
        [json!({"pronouns": "it/its"})]
    );
}

#[test]
fn unsaved_changes_survive_closing_settings_and_errors_are_shown() {
    let mut h = opened();
    write(&mut h, Field::Accent, "blue");
    h.click("profile-save");
    h.rt.frame(0.0);
    assert!(h.rt.find("profile-error").is_some());
    h.click("close-settings");
    h.click("open-settings");
    h.click("settings-profile");
    let edit = h.state().client().unwrap().profile_edit.as_ref().unwrap();
    assert_eq!(edit.accent.text, "blue");
}
