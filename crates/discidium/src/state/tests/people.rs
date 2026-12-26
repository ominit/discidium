use discidium_core::model::UserId;

use super::*;

const NOTE: &str = "/users/@me/notes/1001";

fn note(h: &Harness) -> Option<String> {
    let note = h.state().client().unwrap().note.as_ref();
    note.map(|note| note.text.text.clone())
}

fn open_ada(h: &mut Harness) {
    h.change(|state| state.open_profile(UserId::new(1001), Spot::default().into()));
    h.rt.frame(0.0);
}

#[test]
fn a_note_is_kept_when_the_card_closes() {
    let mut h = in_general();
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.respond("GET", NOTE, 200, json!({"note": "met at a talk"}));
    open_ada(&mut h);
    assert!(h.rt.find("note-field").is_some());
    h.frames_until(|rt| {
        let note = rt.state.client().unwrap().note.as_ref().unwrap();
        note.text.text == "met at a talk"
    });
    h.change(State::close_profile);
    assert!(posted(&h.rt, "PUT", NOTE).is_empty(), "nothing changed");

    open_ada(&mut h);
    h.change(|state| {
        let field = state.note_field();
        field.set_caret(field.text.len());
        field.insert(", likes tea");
    });
    h.change(State::escape);
    h.frames_until(|rt| !posted(rt, "PUT", NOTE).is_empty());
    assert_eq!(
        posted(&h.rt, "PUT", NOTE),
        [json!({"note": "met at a talk, likes tea"})]
    );
    open_ada(&mut h);
    assert_eq!(note(&h).as_deref(), Some("met at a talk, likes tea"));
}

#[test]
fn you_have_no_note_on_yourself() {
    let mut h = in_general();
    h.change(|state| state.open_profile(UserId::new(1000), Spot::default().into()));
    h.rt.frame(0.0);
    assert!(h.rt.find("profile").is_some());
    assert!(h.rt.find("note-field").is_none());
}

fn group(owner: &str) -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "CHANNEL_CREATE",
        json!({
            "id": "5200", "type": 3, "owner_id": owner, "name": "Trip",
            "recipients": [{"id": "1002", "username": "grace"}, {"id": "1003", "username": "linus"}],
        }),
    );
    h.frames_until(|rt| rt.find("channel-5200").is_some());
    h.click("channel-5200");
    h.click("group-settings-button");
    h
}

#[test]
fn an_owner_runs_the_group() {
    let mut h = group("1000");
    let path = "/channels/5200";
    h.change(|state| *state.group_name() = TextEdit::new("Holiday"));
    h.click("group-rename");
    h.frames_until(|rt| !posted(rt, "PATCH", path).is_empty());
    assert_eq!(posted(&h.rt, "PATCH", path), [json!({"name": "Holiday"})]);

    h.click("group-add");
    assert!(h.rt.find("invite-1002").is_none(), "already in the group");
    h.click("invite-1001");
    h.click("adding-done");
    let added = "/channels/5200/recipients/1001";
    h.frames_until(|rt| !posted(rt, "PUT", added).is_empty());
    h.frames_until(|rt| rt.find("group-remove-1001").is_some());

    h.click("group-remove-1001");
    assert!(posted(&h.rt, "DELETE", added).is_empty());
    h.click("confirm-yes");
    h.frames_until(|rt| rt.find("group-person-1001").is_none());

    h.change(State::escape);
    h.rt.frame(0.0);
    assert!(h.rt.find("group-settings").is_none());
}

#[test]
fn only_the_owner_can_remove_people() {
    let mut h = group("1002");
    assert!(h.rt.find("group-person-1003").is_some());
    assert!(h.rt.find("group-remove-1003").is_none());
    assert!(h.rt.find("group-add").is_some());
    h.click("group-add");
    h.change(State::escape);
    h.rt.frame(0.0);
    assert!(
        h.rt.find("group-settings").is_some(),
        "escape goes one step back"
    );
}

#[test]
fn a_group_is_handed_over_after_asking() {
    let mut h = group("1000");
    h.click("group-owner-1003");
    h.click("confirm-yes");
    let path = "/channels/5200";
    h.frames_until(|rt| !posted(rt, "PATCH", path).is_empty());
    assert_eq!(posted(&h.rt, "PATCH", path), [json!({"owner": "1003"})]);
}
