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

fn drag_onto(h: &mut Harness, source: &str, target: &str) -> (f32, f32) {
    let (x, y) = h.point_at(source);
    let to = h.place(target);
    h.rt.pointer_down(x, y);
    h.rt.pointer_move(x, (y + to.1) / 2.0);
    h.rt.frame(1.0 / 60.0);
    h.rt.pointer_move(to.0, to.1);
    h.rt.frame(1.0 / 60.0);
    to
}

#[test]
fn dragging_a_role_moves_it_without_losing_another_roles_draft() {
    let mut h = on_tab(ServerTab::Roles);
    h.click("role-2901");
    h.change(|s| s.change_role(|editor| editor.name = TextEdit::new("Not saved")));
    let (x, y) = drag_onto(&mut h, "role-2902", "role-2901");
    assert!(h.place("role-insertion").1 < y);
    assert!(asked(h.state(), "PATCH", "/guilds/2000/roles").is_empty());
    h.rt.pointer_up(x, y);
    h.frames_until(|rt| {
        idle(rt)
            && role(&rt.state, 2901).unwrap().position == 1
            && role(&rt.state, 2902).unwrap().position == 2
    });
    let sent = asked(h.state(), "PATCH", "/guilds/2000/roles");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].body,
        Some(json!([{ "id": "2901", "position": 1 }, { "id": "2902", "position": 2 }]))
    );
    h.rt.frame(0.5);
    assert!(h.place("role-2902").1 < h.place("role-2901").1);
    assert!(h.rt.find("role-insertion").is_none());
    let editor = h.state().client().unwrap().manage.role.as_ref().unwrap();
    assert_eq!(editor.role, RoleId::new(2901));
    assert_eq!(editor.name.text, "Not saved");
}

#[test]
fn a_gateway_deletion_during_a_drag_invalidates_the_drop() {
    let mut h = on_tab(ServerTab::Roles);
    let (x, y) = drag_onto(&mut h, "role-2901", "role-2902");
    assert!(h.place("role-insertion").1 > y);
    fake(h.state()).dispatch(
        "GUILD_ROLE_DELETE",
        json!({
            "guild_id": GUILD, "role_id": "2901"
        }),
    );
    h.frames_until(|rt| rt.find("role-2901").is_none());
    h.rt.pointer_up(x, y);
    h.rt.frame(0.0);
    assert!(h.rt.find("role-insertion").is_none());
    assert!(h.state().client().unwrap().manage.busy.is_none());
    assert!(asked(h.state(), "PATCH", "/guilds/2000/roles").is_empty());
}

#[test]
fn a_refused_keyboard_move_keeps_the_order_and_can_be_retried() {
    let mut h = on_tab(ServerTab::Roles);
    let path = "/guilds/2000/roles";
    fake(h.state()).respond(
        "PATCH",
        path,
        403,
        json!({ "message": "Missing Permissions", "code": 50013 }),
    );
    let mut moved = role(h.state(), 2901).unwrap();
    let mut other = role(h.state(), 2902).unwrap();
    moved.position = 1;
    other.position = 2;
    fake(h.state()).respond("PATCH", path, 200, json!([moved, other]));
    let pending = fake(h.state()).hold_response("PATCH", path);
    h.rt.frame(0.5);
    h.rt.update(|_, tx| tx.focus("role-2901", true));
    h.rt.frame(0.0);
    h.press(Key::Down, Mods::SHIFT);
    h.frames_until(|rt| !asked(&rt.state, "PATCH", path).is_empty());
    let first = h.state().client().unwrap().manage.busy.unwrap();
    h.press(Key::Down, Mods::SHIFT);
    assert_eq!(h.state().client().unwrap().manage.busy, Some(first));
    pending.send(()).unwrap();
    h.frames_until(|rt| rt.find("manage-error").is_some());
    assert!(says(&h, "Missing Permissions"));
    assert_eq!(asked(h.state(), "PATCH", path).len(), 1);
    assert_eq!(role(h.state(), 2901).unwrap().position, 2);
    h.press(Key::Down, Mods::SHIFT);
    h.frames_until(|rt| idle(rt) && asked(&rt.state, "PATCH", path).len() == 2);
    assert!(h.rt.find("manage-error").is_none());
    assert_eq!(role(h.state(), 2901).unwrap().position, 2);
    for role in [other, moved] {
        fake(h.state()).dispatch(
            "GUILD_ROLE_UPDATE",
            json!({ "guild_id": GUILD, "role": role }),
        );
    }
    h.frames_until(|rt| role(&rt.state, 2901).unwrap().position == 1);
    assert_eq!(asked(h.state(), "PATCH", path).len(), 2);
}

#[test]
fn reselecting_a_role_keeps_its_draft_and_other_admins_changes() {
    let mut h = on_tab(ServerTab::Roles);
    h.click("role-2901");
    h.change(|s| {
        s.change_role(|editor| {
            editor.name = TextEdit::new("Unsaved name");
            editor.color = TextEdit::new("#1");
            editor.permissions.0 |= Permissions::KICK_MEMBERS.0;
        })
    });
    h.click("role-2901");
    h.click("role-2902");
    let mut changed = role(h.state(), 2901).unwrap();
    changed.permissions.0 |= Permissions::BAN_MEMBERS.0;
    changed.hoist = !changed.hoist;
    fake(h.state()).dispatch(
        "GUILD_ROLE_UPDATE",
        json!({"guild_id": GUILD, "role":changed}),
    );
    h.frames_until(|rt| role(&rt.state, 2901).unwrap().hoist == changed.hoist);
    h.click("role-2901");
    let editor = h.state().client().unwrap().manage.role.as_ref().unwrap();
    assert_eq!(editor.name.text, "Unsaved name");
    assert_eq!(editor.color.text, "#1");
    assert!(editor.permissions.contains(Permissions::BAN_MEMBERS));
    assert!(editor.permissions.contains(Permissions::KICK_MEMBERS));
    assert_eq!(editor.hoist, changed.hoist);
}
