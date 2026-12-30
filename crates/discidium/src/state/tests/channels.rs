use discidium_core::model::Permissions;

use super::servers::{asked, fake, in_server, says, write};
use super::*;
use crate::state::channels::ChannelTab;

fn channel(state: &State, id: u64) -> Option<discidium_core::model::Channel> {
    let session = &state.client().unwrap().session;
    session.cache().channel(ChannelId::new(id)).cloned()
}

pub(super) fn long_names() -> (Harness, [&'static str; 3]) {
    let mut recording = Recording::demo();
    let channel = "community-discussions-about-upcoming-events-and-new-member-introductions";
    let thread =
        "Planning the parser rewrite and deciding which parts to ship before the next release";
    let group = "Friday night games with the folks from the last tournament";
    for entry in &mut recording.entries {
        if let discidium_replay::Entry::GatewayReceived { payload } = entry
            && payload["t"] == "READY"
        {
            let ready = &mut payload["d"];
            ready["private_channels"][1]["name"] = json!(group);
            ready["guilds"][0]["channels"][1]["name"] = json!(channel);
            ready["guilds"][0]["threads"][0]["name"] = json!(thread);
        }
    }

    let mut h = Harness::with(recording);
    h.frames_until(connected);
    (h, [group, channel, thread])
}

#[test]
fn hovering_a_conversation_name_shows_the_full_name_only_when_cut() {
    let (mut h, [group, channel, thread]) = long_names();
    let check = |h: &mut Harness, parent: &str, name: &str, cut: bool| {
        h.rt.frame(0.5);
        let label = h
            .rt
            .elements()
            .into_iter()
            .find(|el| !el.exiting && el.path.contains(parent) && el.text.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("missing {name} in {parent}"));
        assert_eq!(label.text_cut, cut, "{parent}");
        let [x, y, w, height] = label.visible;
        h.rt.pointer_move(x + w / 2.0, y + height / 2.0);
        for _ in 0..5 {
            h.rt.frame(0.2);
        }
        assert_eq!(
            h.rt.help_tooltip().map(|(text, _)| text),
            cut.then_some(name),
            "{parent}"
        );
    };
    check(&mut h, "channel-5000/", "Ada", false);
    check(&mut h, "channel-5100/", group, true);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    check(&mut h, "channel-2101/", channel, true);
    check(&mut h, "channel-2110/", thread, true);
    h.click("channel-2110");
    h.frames_until(|rt| rt.find("msg-3102").is_some());
    check(&mut h, "header-parent/", channel, true);
    check(&mut h, "channel-title", thread, true);
}

#[test]
fn a_private_channel_is_made_in_its_category_and_opened() {
    let mut h = in_server();
    h.right_click("channel-2100");
    h.click("context-new-channel");
    write(&mut h, "secret plans");
    h.click("new-channel-private");
    h.click("manage-submit");
    h.frames_until(|rt| {
        let client = rt.state.client().unwrap();
        client.manage.dialog.is_none()
            && client
                .snapshot
                .channel
                .as_ref()
                .is_some_and(|open| open.title == "secret plans" && open.private)
    });
    let sent = asked(h.state(), "POST", "/guilds/2000/channels");
    assert_eq!(
        sent[0].body,
        Some(json!({
            "type": 0, "name": "secret plans", "parent_id": "2100",
            "permission_overwrites": [
                { "id": "2000", "type": 0, "allow": "0", "deny": "1024" },
                { "id": "1000", "type": 1, "allow": "1024", "deny": "0" },
            ],
        }))
    );
}

#[test]
fn saving_a_channel_sends_only_what_changed() {
    let mut h = in_server();
    h.right_click("channel-2101");
    h.click("context-edit-channel");
    h.click("save-channel");
    h.click("channel-slow-2");
    h.click("channel-age");
    h.click("save-channel");
    h.frames_until(|rt| channel(&rt.state, 2101).unwrap().nsfw);
    let sent = asked(h.state(), "PATCH", "/channels/2101");
    assert_eq!(sent.len(), 1, "saving with no changes sends nothing");
    assert_eq!(
        sent[0].body,
        Some(json!({ "rate_limit_per_user": 10, "nsfw": true }))
    );
}

#[test]
fn a_deleted_channel_closes_after_you_confirm() {
    let mut h = in_server();
    h.right_click("channel-2101");
    h.click("context-delete-channel");
    assert!(asked(h.state(), "DELETE", "/channels/2101").is_empty());
    h.click("confirm-yes");
    h.frames_until(|rt| {
        rt.find("channel-2101").is_none() && rt.state.client().unwrap().channel.is_none()
    });
}

#[test]
fn permissions_for_a_role_are_added_changed_and_removed() {
    let mut h = in_server();
    let general = ChannelId::new(2101);
    h.change(|state| state.open_channel_settings(general, ChannelTab::Permissions));
    h.click("overwrite-add");
    write(&mut h, "maint");
    h.click("overwrite-2901");
    h.click("stance-10-deny");
    h.click("stance-4-allow");
    h.click("save-overwrite");
    let overwrites = |state: &State| channel(state, 2101).unwrap().permission_overwrites;
    h.frames_until(|rt| !overwrites(&rt.state).is_empty());
    let saved = overwrites(h.state())[0];
    assert_eq!(saved.id.get(), 2901);
    assert_eq!(saved.deny, Permissions::VIEW_CHANNEL);
    assert_eq!(saved.allow, Permissions::MANAGE_CHANNELS);
    h.frames_until(|rt| rt.state.client().unwrap().manage.busy.is_none());
    h.click("remove-overwrite");
    h.frames_until(|rt| overwrites(&rt.state).is_empty());
}

#[test]
fn dragging_a_channel_onto_another_reorders_them() {
    let mut h = in_server();
    h.rt.frame(0.5);
    let from = h.rt.find("channel-2101").unwrap();
    let to = h.rt.find("channel-2103").unwrap();
    h.rt.pointer_down(from.0, from.1);
    for step in 1..=10_u8 {
        let part = f32::from(step) / 10.0;
        h.rt.pointer_move(from.0, from.1 + (to.1 - from.1) * part);
        h.rt.frame(1.0 / 60.0);
    }
    h.rt.pointer_up(to.0, to.1);
    h.frames_until(|rt| channel(&rt.state, 2101).unwrap().position == Some(2));
    let sent = asked(h.state(), "PATCH", "/guilds/2000/channels");
    assert_eq!(
        sent[0].body,
        Some(json!([
            { "id": "2102", "position": 0 }, { "id": "2103", "position": 1 },
            { "id": "2101", "position": 2 }, { "id": "2104", "position": 3 },
        ]))
    );
    assert!(h.state().client().unwrap().manage.drop_on.is_none());
}

fn as_a_plain_member(extra: &serde_json::Value) -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let mut me = json!({ "user": { "id": "1000", "username": "you" }, "roles": [] });
    me.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    fake(h.state()).dispatch(
        "GUILD_CREATE",
        json!({
            "id": "4000", "name": "Game Night", "owner_id": "1002",
            "roles": [{ "id": "4000", "name": "@everyone", "permissions": "68608" }],
            "channels": [{ "id": "4101", "type": 0, "name": "lobby", "rate_limit_per_user": 60 }],
            "members": [me],
        }),
    );
    h.frames_until(|rt| channel(&rt.state, 4101).unwrap().rate_limit_per_user == Some(60));
    h.change(|state| state.select_guild(GuildId::new(4000)));
    h.frames_until(|rt| rt.state.client().unwrap().snapshot.channel.is_some());
    h
}

#[test]
fn slow_mode_counts_down_and_keeps_what_you_typed() {
    let mut h = as_a_plain_member(&json!({}));
    assert!(says(&h, "one message every minute"));
    let send = |h: &mut Harness, text: &str| {
        write(h, text);
        h.rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
    };
    send(&mut h, "first");
    h.frames_until(|rt| {
        let shown = &rt.state.client().unwrap().snapshot.channel;
        let slow = shown.as_ref().unwrap().slowmode.clone().unwrap();
        slow.contains("send again in 0:5") || slow.contains("send again in 1:00")
    });
    send(&mut h, "second");
    h.rt.frame(0.1);
    assert_eq!(h.state().client().unwrap().composer.text, "second");
    assert_eq!(asked(h.state(), "POST", "/channels/4101/messages").len(), 1);
}

#[test]
fn a_time_out_replaces_the_message_bar() {
    let h = as_a_plain_member(&json!({
        "communication_disabled_until": "2999-01-01T00:00:00+00:00",
    }));
    assert!(h.rt.find("timed-out").is_some());
    assert!(h.rt.find("composer").is_none());
    assert!(says(&h, "You're timed out in this server until 299"));
}

#[test]
fn plain_members_get_no_channel_tools() {
    let mut h = as_a_plain_member(&json!({}));
    h.right_click("channel-4101");
    assert!(h.rt.find("context-read").is_some());
    assert!(h.rt.find("context-edit-channel").is_none());
    assert!(h.rt.find("context-delete-channel").is_none());
}
