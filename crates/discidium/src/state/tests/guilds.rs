use discidium_core::model::{Permissions, Role, RoleId};

use super::servers::{asked, fake, in_server, says, write};
use super::*;
use crate::state::guilds::IconChange;
use crate::state::servers::{Dialog, ServerTab};

const GUILD: GuildId = GuildId::new(2000);
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

fn role(state: &State, id: u64) -> Option<Role> {
    let session = &state.client().unwrap().session;
    let cache = session.cache();
    let found = cache
        .roles(GUILD)
        .into_iter()
        .find(|role| role.id == RoleId::new(id))
        .cloned();
    drop(cache);
    found
}

fn on_tab(tab: ServerTab) -> Harness {
    let mut h = in_server();
    h.change(|state| state.open_server(GUILD, tab));
    h
}

fn idle(rt: &mut Runtime<State>) -> bool {
    rt.state.client().unwrap().manage.busy.is_none()
}

#[test]
fn a_new_server_is_made_with_an_icon_and_opened() {
    let mut h = in_server();
    let dir = tempfile::tempdir().unwrap();
    let icon = dir.path().join("icon.png");
    std::fs::write(&icon, PNG).unwrap();
    h.click("add-server");
    h.click("join-create");
    write(&mut h, "Test Kitchen");
    h.change(|state| state.load_icon(icon));
    h.frames_until(|rt| {
        matches!(
            &rt.state.client().unwrap().manage.dialog,
            Some(Dialog::NewServer(dialog)) if dialog.icon.is_some()
        )
    });
    h.click("manage-submit");
    h.frames_until(|rt| {
        let client = rt.state.client().unwrap();
        client.snapshot.sidebar_title == "Test Kitchen" && client.manage.dialog.is_none()
    });
    let body = asked(h.state(), "POST", "/guilds")[0].body.clone().unwrap();
    assert_eq!(body["name"], "Test Kitchen");
    assert_eq!(body["icon"], "data:image/png;base64,iVBORw0KGgo=");
}

#[test]
fn a_file_that_is_not_a_picture_is_refused() {
    let mut h = on_tab(ServerTab::Overview);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.png");
    std::fs::write(&file, "not a picture").unwrap();
    h.change(|state| state.load_icon(file));
    h.frames_until(|rt| rt.find("manage-error").is_some());
    assert!(says(&h, "not a PNG, JPEG, GIF or WebP picture"));
}

#[test]
fn a_server_is_renamed_from_its_settings() {
    let mut h = in_server();
    h.click("sidebar-header");
    h.click("context-server");
    h.change(|state| {
        let editor = state.manage_field(crate::state::servers::Field::ServerName);
        *editor = TextEdit::new("Rust Nook");
    });
    h.click("save-server");
    h.frames_until(|rt| rt.state.client().unwrap().snapshot.sidebar_title == "Rust Nook");
    assert_eq!(
        asked(h.state(), "PATCH", "/guilds/2000")[0].body,
        Some(json!({ "name": "Rust Nook" }))
    );
    let server = h.state().client().unwrap().manage.server.as_ref();
    assert_eq!(server.unwrap().icon, IconChange::Keep);
}

#[test]
fn deleting_a_server_needs_its_name_and_a_code() {
    let mut h = in_server();
    let path = "/guilds/2000";
    fake(h.state()).respond(
        "DELETE",
        path,
        401,
        json!({ "code": 60003, "mfa": { "ticket": "t", "methods": [{ "type": "totp" }] } }),
    );
    fake(h.state()).respond("DELETE", path, 204, serde_json::Value::Null);
    fake(h.state()).respond("POST", "/mfa/finish", 200, json!({ "token": "proof" }));
    h.click("sidebar-header");
    assert!(h.rt.find("context-leave").is_none(), "owners can't leave");
    h.click("context-delete-server");
    write(&mut h, "Rust");
    h.click("manage-submit");
    h.frames_until(|rt| rt.find("manage-error").is_some());
    assert!(asked(h.state(), "DELETE", path).is_empty());
    write(&mut h, " Corner");
    h.click("manage-submit");
    h.frames_until(|rt| rt.find("check-code").is_some());
    write(&mut h, "123 456");
    h.click("check-submit");
    h.frames_until(|rt| rt.state.client().unwrap().manage.dialog.is_none());
    assert_eq!(asked(h.state(), "DELETE", path).len(), 2);
    assert_eq!(
        asked(h.state(), "POST", "/mfa/finish")[0].body,
        Some(json!({ "ticket": "t", "mfa_type": "totp", "data": "123456" }))
    );
}

#[test]
fn a_role_is_made_edited_and_deleted() {
    let mut h = on_tab(ServerTab::Roles);
    h.click("new-role");
    h.frames_until(|rt| rt.find("role-name").is_some());
    h.frames_until(idle);
    let id = h
        .state()
        .client()
        .unwrap()
        .manage
        .role
        .as_ref()
        .unwrap()
        .role;
    assert_eq!(
        role(h.state(), id.get()).unwrap().permissions,
        Permissions::NONE
    );
    h.change(|state| {
        state.change_role(|editor| {
            editor.name = TextEdit::new("Greeter");
            editor.color = TextEdit::new("nope");
            editor.permissions = Permissions::KICK_MEMBERS;
        });
    });
    h.click("save-role");
    h.frames_until(|rt| rt.find("manage-error").is_some());
    h.click("role-color-e91e63");
    h.click("save-role");
    h.frames_until(|rt| role(&rt.state, id.get()).unwrap().name == "Greeter");
    let saved = role(h.state(), id.get()).unwrap();
    assert_eq!(saved.color, 0xe9_1e63);
    assert_eq!(saved.permissions, Permissions::KICK_MEMBERS);
    h.frames_until(idle);
    h.click("delete-role");
    h.click("confirm-yes");
    h.frames_until(|rt| role(&rt.state, id.get()).is_none());
}

#[test]
fn a_role_moves_past_the_one_below() {
    let mut h = on_tab(ServerTab::Roles);
    h.click("role-2901");
    h.click("role-down");
    h.frames_until(|rt| role(&rt.state, 2901).unwrap().position == 1);
    assert_eq!(
        asked(h.state(), "PATCH", "/guilds/2000/roles")[0].body,
        Some(json!([{ "id": "2901", "position": 1 }, { "id": "2902", "position": 2 }]))
    );
}
