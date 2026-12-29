use super::*;
use crate::state::servers::{Dialog, Page, ServerTab};

const ADA: discidium_core::model::UserId = discidium_core::model::UserId::new(1001);

pub(super) fn in_server() -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some() && rt.find("member-1001").is_some());
    h
}

pub(super) fn fake(state: &State) -> &FakeDiscord {
    state.backend.replay.as_ref().unwrap()
}

pub(super) fn asked(
    state: &State,
    method: &str,
    path: &str,
) -> Vec<discidium_replay::ReceivedRequest> {
    fake(state)
        .requests()
        .into_iter()
        .filter(|request| request.method == method && request.path == path)
        .collect()
}

pub(super) fn write(h: &mut Harness, text: &str) {
    h.rt.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Mods::default(),
    });
}

pub(super) fn says(h: &Harness, wanted: &str) -> bool {
    h.texts().iter().any(|text| text.contains(wanted))
}

fn no_dialog(rt: &Runtime<State>) -> bool {
    rt.state.client().unwrap().manage.dialog.is_none()
}

#[test]
fn server_lists_wait_for_reconnection_and_actions_stay_unsent() {
    let mut h = in_server();
    let guild = GuildId::new(2000);
    let session = h.state().client().unwrap().session.clone();
    let connection = |state| Inbox::Client {
        session: session.id(),
        event: ClientEvent::Connection(state),
    };
    h.change(|state| {
        state.receive(connection(ConnectionState::Reconnecting {
            reason: "disconnected".to_owned(),
        }));
        state.open_server(guild, ServerTab::Invites);
    });
    h.rt.frame(0.0);
    assert!(session.cache().invites(guild).is_none());
    h.change(|state| {
        state.open_server(guild, ServerTab::Bans);
        state.more_bans(guild);
        state.open_member_task(guild, ADA, crate::state::servers::MemberTask::Kick);
        state.submit_member_task();
    });
    h.rt.frame(0.0);
    assert!(session.cache().bans(guild).is_none());
    let manage = &h.state().client().unwrap().manage;
    assert!(manage.busy.is_none());
    assert!(manage.error.is_some());
    h.change(|state| {
        state.close_dialog();
        state.receive(connection(ConnectionState::Connected));
    });
    h.frames_until(|_| {
        matches!(
            session.cache().bans(guild),
            Some(discidium_core::Listing::Ready(_))
        )
    });
    assert_eq!(
        asked(h.state(), "GET", "/guilds/2000/bans?limit=1000").len(),
        1
    );
    assert!(asked(h.state(), "GET", "/guilds/2000/invites").is_empty());
    assert!(asked(h.state(), "DELETE", "/guilds/2000/members/1001").is_empty());
}

#[test]
fn an_invite_is_made_changed_and_sent_to_a_friend() {
    let mut h = in_server();
    h.click("sidebar-header");
    h.click("context-invite");
    h.frames_until(|rt| rt.find("invite-copy").is_some());
    let path = "/channels/2101/invites";
    assert_eq!(
        asked(h.state(), "POST", path)[0].body,
        Some(
            json!({ "max_age": 604_800, "max_uses": 0, "target_type": null, "temporary": false, "flags": 0 })
        )
    );
    h.click("invite-send-1001");
    h.frames_until(|rt| {
        let manage = &rt.state.client().unwrap().manage;
        manage.invite().is_some_and(|open| open.sent.contains(&ADA))
    });
    assert!(h.rt.find("invite-send-1001").is_none());

    h.click("invite-age-1");
    h.click("invite-uses-3");
    assert!(h.rt.find("invite-copy").is_none());
    h.click("invite-renew");
    h.frames_until(|rt| rt.find("invite-copy").is_some());
    assert_eq!(
        asked(h.state(), "POST", path)[1].body,
        Some(
            json!({ "max_age": 3600, "max_uses": 10, "target_type": null, "temporary": false, "flags": 0 })
        )
    );
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert!(no_dialog(&h.rt));
}

#[test]
fn invites_are_listed_and_revoked() {
    let mut h = in_server();
    h.click("sidebar-header");
    h.click("context-invite");
    h.frames_until(|rt| rt.find("invite-copy").is_some());
    let code = {
        let manage = &h.state().client().unwrap().manage;
        manage.invite().unwrap().invite.clone().unwrap().code
    };
    h.click("invite-done");
    h.change(|state| state.open_server(GuildId::new(2000), ServerTab::Invites));
    let row = format!("invite-{code}");
    h.frames_until(|rt| rt.find(&row).is_some());
    assert!(says(&h, "never expires"));
    h.click(&format!("revoke-invite-{code}"));
    h.frames_until(|rt| rt.find(&row).is_none());
    assert_eq!(
        asked(h.state(), "DELETE", &format!("/invites/{code}")).len(),
        1
    );
    assert!(says(&h, "no invites right now"));
}

#[test]
fn someone_is_banned_from_the_member_list_and_unbanned_again() {
    let mut h = in_server();
    h.right_click("member-1001");
    h.click("member-ban");
    h.click("ban-delete-1");
    h.click("member-reason");
    write(&mut h, "spam");
    h.click("manage-submit");
    h.frames_until(no_dialog_mut);
    let ban = asked(h.state(), "PUT", "/guilds/2000/bans/1001");
    assert_eq!(ban[0].body, Some(json!({ "delete_message_seconds": 3600 })));
    assert_eq!(ban[0].headers["x-audit-log-reason"], "spam");

    h.change(|state| state.open_server(GuildId::new(2000), ServerTab::Bans));
    h.frames_until(|rt| rt.find("ban-1001").is_some());
    assert!(says(&h, "spam"));
    h.click("unban-1001");
    h.frames_until(|rt| rt.find("ban-1001").is_none());
}

fn no_dialog_mut(rt: &mut Runtime<State>) -> bool {
    no_dialog(rt)
}

#[test]
fn a_refused_kick_keeps_the_dialog_and_says_why() {
    let mut h = in_server();
    fake(h.state()).respond(
        "DELETE",
        "/guilds/2000/members/1001",
        403,
        json!({ "message": "Missing Permissions", "code": 50013 }),
    );
    h.right_click("member-1001");
    h.click("member-kick");
    h.click("manage-submit");
    h.frames_until(|rt| rt.find("manage-error").is_some());
    assert!(says(&h, "Missing Permissions"));
    assert!(h.rt.find("member-1001").is_some());
}

#[test]
fn a_time_out_is_given_and_taken_back() {
    let mut h = in_server();
    h.right_click("member-1001");
    h.click("member-time-out");
    h.click("time-out-3");
    h.click("manage-submit");
    let guild = GuildId::new(2000);
    let silenced = move |state: &State| {
        let session = &state.client().unwrap().session;
        session.cache().timed_out_until(guild, ADA)
    };
    h.frames_until(|rt| silenced(&rt.state).is_some() && no_dialog(rt));
    let left = silenced(h.state()).unwrap().saturating_sub(unix_ms());
    assert!((3_500_000..=3_600_000).contains(&left), "{left}");
    h.right_click("member-1001");
    assert!(h.rt.find("member-time-out").is_none());
    h.click("member-end-time-out");
    h.frames_until(|rt| silenced(&rt.state).is_none());
}

#[test]
fn nicknames_and_roles_change_from_the_member_menu() {
    let mut h = in_server();
    h.right_click("member-1001");
    h.click("member-nickname");
    write(&mut h, "Countess");
    h.click("manage-submit");
    h.frames_until(no_dialog_mut);
    assert!(says(&h, "Countess"));

    h.right_click("member-1001");
    h.click("member-roles");
    h.click("member-role-2902");
    let holds = |state: &State, role: u64| {
        let session = &state.client().unwrap().session;
        let cache = session.cache();
        let found = cache
            .member_roles(GuildId::new(2000), ADA)
            .iter()
            .any(|held| held.id.get() == role);
        drop(cache);
        found
    };
    h.frames_until(|rt| holds(&rt.state, 2902));
    h.click("member-role-2901");
    h.frames_until(|rt| !holds(&rt.state, 2901));
    assert!(matches!(
        h.state().client().unwrap().manage.dialog,
        Some(Dialog::Member(_))
    ));
}

#[test]
fn your_own_nickname_uses_your_own_route() {
    let mut h = in_server();
    h.click("sidebar-header");
    h.click("context-nickname");
    write(&mut h, "Boss");
    h.click("manage-submit");
    h.frames_until(no_dialog_mut);
    let sent = asked(h.state(), "PATCH", "/guilds/2000/members/@me");
    assert_eq!(sent[0].body, Some(json!({ "nick": "Boss" })));
}

#[test]
fn someone_in_voice_is_muted_and_disconnected() {
    let mut h = in_server();
    h.right_click("voice-2201-1002");
    h.click("member-mute");
    h.frames_until(|rt| {
        let session = &rt.state.client().unwrap().session;
        let grace = discidium_core::model::UserId::new(1002);
        session
            .cache()
            .voice_state(GuildId::new(2000), grace)
            .is_some_and(|state| state.mute)
    });
    h.right_click("voice-2201-1002");
    h.click("member-disconnect");
    h.frames_until(|rt| rt.find("voice-2201-1002").is_none());
}

#[test]
fn people_who_run_nothing_see_no_server_tools() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.change(|state| {
        let guild = ContextTarget::Guild(GuildId::new(4000));
        state.open_context(guild, Spot::default());
    });
    h.rt.frame(0.0);
    assert!(h.rt.find("context-leave").is_some());
    assert!(h.rt.find("context-invite").is_none());
    assert!(h.rt.find("context-server").is_none());
}

#[test]
fn escape_closes_the_code_question_before_the_dialog_and_the_page() {
    let mut h = in_server();
    fake(h.state()).respond(
        "DELETE",
        "/guilds/2000/members/1001",
        401,
        json!({ "code": 60003, "mfa": { "ticket": "t", "methods": [{ "type": "totp" }] } }),
    );
    h.change(|state| state.open_server(GuildId::new(2000), ServerTab::Bans));
    h.change(|state| {
        state.open_member_task(
            GuildId::new(2000),
            ADA,
            crate::state::servers::MemberTask::Kick,
        );
    });
    h.click("manage-submit");
    h.frames_until(|rt| rt.find("check-code").is_some());
    h.change(State::escape);
    h.frames_until(|rt| rt.find("check-code").is_none());
    let manage = |state: &State| {
        let manage = &state.client().unwrap().manage;
        (manage.dialog.is_some(), manage.page)
    };
    let page = Some(Page::Server(GuildId::new(2000), ServerTab::Bans));
    assert_eq!(manage(h.state()), (true, page));
    h.change(State::escape);
    assert_eq!(manage(h.state()), (false, page));
    h.change(State::escape);
    assert_eq!(manage(h.state()), (false, None));
}

#[test]
fn escape_works_while_typing_a_reason() {
    let mut h = in_server();
    h.right_click("member-1001");
    h.click("member-kick");
    write(&mut h, "because");
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert!(no_dialog(&h.rt));
    assert!(asked(h.state(), "DELETE", "/guilds/2000/members/1001").is_empty());
}
