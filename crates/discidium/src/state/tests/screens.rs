use discidium_core::FileSource;

use super::*;

fn fake(h: &Harness) -> &FakeDiscord {
    h.state().backend.replay.as_ref().unwrap()
}

fn client(h: &Harness) -> &ClientScreen {
    h.state().client().unwrap()
}

fn asked_for_messages(rt: &Runtime<State>) -> bool {
    rt.state
        .backend
        .replay
        .iter()
        .flat_map(FakeDiscord::requests)
        .any(|request| request.path.contains("/messages?"))
}

fn settle(h: &mut Harness) {
    for _ in 0..20 {
        h.rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_locked_account_says_so_and_waits_for_discord() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    fake(&h).dispatch(
        "USER_REQUIRED_ACTION_UPDATE",
        json!({"required_action": "REQUIRE_VERIFIED_PHONE"}),
    );
    h.frames_until(|rt| rt.find("locked").is_some());
    assert!(
        h.texts()
            .iter()
            .any(|text| text.contains("Verify a phone number"))
    );
    h.change(|state| state.select_guild(GuildId::new(2000)));
    settle(&mut h);
    assert!(!asked_for_messages(&h.rt));

    fake(&h).dispatch(
        "USER_REQUIRED_ACTION_UPDATE",
        json!({"required_action": null}),
    );
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    assert!(h.rt.find("locked").is_none());
}

#[test]
fn refused_history_can_be_tried_again() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    let path = "/channels/2103/messages?limit=50";
    fake(&h).respond(
        "GET",
        path,
        403,
        json!({"code": 50001, "message": "Missing Access"}),
    );
    h.click("channel-2103");
    h.frames_until(|rt| rt.find("history-error").is_some());
    assert!(h.texts().iter().any(|text| text.contains("Missing Access")));

    let asked = |rt: &Runtime<State>| posted(rt, "GET", path).len();
    assert_eq!(asked(&h.rt), 1);
    h.click("retry-history");
    h.frames_until(|rt| asked(rt) == 2);
}

#[test]
fn going_back_to_a_server_opens_the_last_channel() {
    let mut h = in_general();
    h.click("channel-2102");
    h.click("home");
    h.click("guild-2000");
    assert_eq!(client(&h).channel, Some(ChannelId::new(2102)));
}

#[test]
fn returning_to_cached_history_does_not_request_it_again() {
    let mut h = in_general();
    let channel = ChannelId::new(2101);
    let loads = |h: &Harness| posted(&h.rt, "GET", "/channels/2101/messages?limit=50").len();
    assert_eq!(loads(&h), 1);
    h.click("channel-2102");
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    h.click("channel-2101");
    assert!(h.rt.find("msg-3005").is_some());
    assert!(!client(&h).session.history_loading(channel));
    assert_eq!(loads(&h), 1);
}

#[test]
fn opening_the_same_channel_keeps_the_draft() {
    let mut h = in_general();
    h.change(|state| state.composer_field().insert("half a thought"));
    h.click("channel-2101");
    assert_eq!(h.state().client().unwrap().composer.text, "half a thought");
}

#[test]
fn attached_files_wait_for_enter() {
    let mut h = in_general();
    let dir = tempfile::tempdir().unwrap();
    let keep = dir.path().join("keep.txt");
    let drop = dir.path().join("drop.txt");
    std::fs::write(&keep, "keep").unwrap();
    std::fs::write(&drop, "drop").unwrap();
    h.change(|state| state.stage(vec![keep, drop]));
    h.rt.frame(0.0);
    let ids: Vec<u64> = client(&h).files.iter().map(|file| file.id).collect();
    h.click(&format!("unstage-{}", ids[1]));
    assert_eq!(client(&h).files.len(), 1);
    assert_eq!(client(&h).files[0].name, "keep.txt");
    assert!(posted(&h.rt, "POST", "/channels/2101/messages").is_empty());

    h.change(|state| state.composer_field().insert("here"));
    h.change(|state| state.send());
    assert!(client(&h).files.is_empty());
    h.frames_until(|rt| !posted(rt, "POST", "/channels/2101/messages").is_empty());
    let sent = posted(&h.rt, "POST", "/channels/2101/messages").remove(0);
    assert_eq!(sent["content"], "here");
    assert_eq!(sent["attachments"][0]["filename"], "keep.txt");
    h.frames_until(|rt| rt.state.client().unwrap().uploading == 0);
}

#[test]
fn a_pasted_image_is_staged_with_a_preview() {
    let mut h = in_general();
    h.change(|state| state.stage_image(vec![1, 2, 3]));
    let staged = h.change(|state| std::mem::take(&mut state.client_mut().unwrap().files));
    assert!(staged[0].preview.is_some());
    let files = files::outgoing(&staged);
    assert!(matches!(&files[0].source, FileSource::Memory { bytes, .. } if **bytes == [1, 2, 3]));
}

#[test]
fn an_attached_picture_can_be_viewed_and_marked_as_a_spoiler() {
    let mut h = in_general();
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="1120"/>"#;
    h.change(|state| state.stage_image(svg.to_vec()));
    let id = client(&h).files[0].id;
    let view = format!("view-staged-{id}");
    h.frames_until(|rt| rt.find(&view).is_some());
    h.rt.frame(0.5);
    h.frames_until(|_| true);
    h.click(&view);
    h.frames_until(|rt| rt.find("lightbox").is_some());
    let open = client(&h).lightbox.clone().unwrap();
    assert_eq!(open.size(Some([4000, 1000])), (960, 240));
    assert_eq!(open.size(Some([300, 200])), (300, 200));
    assert!(h.rt.find("lightbox-original").is_none());
    h.click("lightbox-close");

    h.click(&format!("spoiler-{id}"));
    assert_eq!(client(&h).files[0].name, "image.png");
    h.change(|state| state.send());
    let path = "/channels/2101/messages";
    h.frames_until(|rt| !posted(rt, "POST", path).is_empty());
    let sent = posted(&h.rt, "POST", path).remove(0);
    assert_eq!(sent["attachments"][0]["filename"], "SPOILER_image.png");
}

#[test]
fn collapsing_a_category_hides_its_channels_and_tells_discord() {
    let mut h = in_general();
    let category = client(&h)
        .snapshot
        .channels
        .iter()
        .find(|item| item.look == crate::snapshot::ChannelLook::Category)
        .unwrap()
        .id;
    h.click(&format!("channel-{category}"));
    let shown: Vec<ChannelId> = client(&h)
        .snapshot
        .channels
        .iter()
        .map(|item| item.id)
        .collect();
    assert!(
        shown.contains(&ChannelId::new(2101)),
        "the open channel stays"
    );
    assert!(!shown.contains(&ChannelId::new(2104)));
    let path = "/users/@me/guilds/settings";
    h.frames_until(|rt| !posted(rt, "PATCH", path).is_empty());
    assert_eq!(
        posted(&h.rt, "PATCH", path)[0]["guilds"]["2000"]["channel_overrides"]
            [category.to_string()],
        json!({"collapsed": true})
    );
}

#[test]
fn a_status_picked_on_another_client_is_followed() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let settings = discidium_core::model::UserSettings {
        has_status: true,
        status: Some(discidium_core::model::Status::Invisible),
        ..discidium_core::model::UserSettings::default()
    };
    fake(&h).dispatch(
        "USER_SETTINGS_PROTO_UPDATE",
        json!({"settings": {"type": 1, "proto": settings.to_proto()}, "partial": true}),
    );
    h.frames_until(|rt| {
        rt.state.backend.replay.as_ref().is_some_and(|fake| {
            fake.sent()
                .iter()
                .any(|payload| payload["op"] == 3 && payload["d"]["status"] == "invisible")
        })
    });
    let presences = fake(&h)
        .sent()
        .iter()
        .filter(|payload| payload["op"] == 3)
        .count();
    h.state().report_presence();
    h.state().report_presence();
    settle(&mut h);
    let after = fake(&h)
        .sent()
        .iter()
        .filter(|payload| payload["op"] == 3)
        .count();
    assert_eq!(presences, after, "an unchanged presence isn't sent again");
}

#[test]
fn closing_a_conversation_asks_discord_to_close_it() {
    let mut h = Harness::demo();
    h.frames_until(|rt| rt.find("channel-5000").is_some());
    h.right_click("channel-5000");
    h.click("context-close");
    h.frames_until(|rt| !posted(rt, "DELETE", "/channels/5000?silent=false").is_empty());
}

#[test]
fn hovering_a_message_offers_its_actions() {
    let mut h = in_general();
    let (x, y) = h.rt.find("msg-3005").unwrap();
    h.rt.pointer_move(x, y);
    h.click("quick-reply-3005");
    assert!(matches!(client(&h).draft, Draft::Reply { .. }));
    h.click("more-3005");
    assert!(h.rt.find("message-actions").is_some());
}

#[test]
fn clicking_beside_a_dialog_closes_it() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("add-server");
    let press = |h: &mut Harness, x, y| {
        h.rt.frame(0.5);
        h.rt.pointer_down(x, y);
        h.rt.pointer_up(x, y);
        h.rt.frame(0.0);
    };
    let (x, y) = h.rt.find("join-dialog").unwrap();
    press(&mut h, x, y);
    assert!(h.rt.find("join-dialog").is_some());
    press(&mut h, 20.0, 740.0);
    assert!(h.rt.find("join-dialog").is_none());
}

fn drags_the_window(h: &mut Harness, x: f32, y: f32) -> bool {
    h.rt.frame(0.5);
    h.rt.pointer_down(x, y);
    let at_once = h.rt.take_titlebar_action();
    h.rt.pointer_move(x + 10.0, y);
    let action = at_once.or_else(|| h.rt.take_titlebar_action());
    h.rt.pointer_up(x + 10.0, y);
    h.rt.frame(0.0);
    action == Some(rune::TitlebarAction::Drag)
}

#[test]
fn the_title_bar_names_the_place_and_moves_the_window() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let place = |h: &Harness| h.texts().into_iter().next();
    assert_eq!(place(&h).as_deref(), Some("Direct messages"));
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3002").is_some());
    assert!(h.texts().iter().take(2).any(|text| text == "Rust Corner"));

    let (x, y) = h.rt.find("window-title").unwrap();
    assert!(drags_the_window(&mut h, x, y));
    assert!(!drags_the_window(&mut h, x, y + 60.0));
    h.change(|state| state.show_settings(Some(SettingsPage::Account)));
    assert!(drags_the_window(&mut h, x, y));
    assert!(h.state().client().unwrap().settings.is_some());
}

#[test]
fn a_message_menu_stays_inside_the_window_wherever_it_opens() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3002").is_some());
    for (width, height) in [(1200.0, 760.0), (720.0, 480.0)] {
        h.rt.set_viewport((width, height), 1.0);
        for down in [0.2, 0.5, 0.8] {
            let spot = Spot {
                x: width * 0.6,
                y: height * down,
            };
            h.change(|state| state.open_message_menu(MessageId::new(3002), spot));
            h.rt.frame(0.5);
            for key in ["pick-3002-0", "delete-3002"] {
                let (x, y) = h.rt.find(key).unwrap();
                assert!(
                    (0.0..width).contains(&x) && (0.0..height).contains(&y),
                    "{key} is at {x}, {y} in {width} by {height}"
                );
            }
            h.change(State::close_message_menu);
        }
    }
}

fn hold_shift(h: &mut Harness, held: bool) {
    h.rt.physical_input(rune::PhysicalInput::Modifiers(Mods {
        shift: held,
        ..Mods::default()
    }));
    h.rt.frame(0.0);
}

#[test]
fn holding_shift_offers_every_action_for_the_hovered_message() {
    let mut h = in_general();
    let clipboard = rune::clipboard::memory();
    h.rt.use_clipboard(&clipboard);
    let (x, y) = h.rt.find("msg-3005").unwrap();
    h.rt.pointer_move(x, y);
    h.rt.frame(0.0);
    assert!(h.rt.find("tap-3005-0").is_some());
    assert!(h.rt.find("quick-delete-3005").is_none());

    hold_shift(&mut h, true);
    assert!(h.rt.find("quick-delete-3005").is_some());
    h.click("quick-id-3005");
    assert_eq!(clipboard.text().unwrap().as_str(), "3005");

    hold_shift(&mut h, false);
    assert!(h.rt.find("quick-delete-3005").is_none());
}

#[test]
fn moving_between_messages_with_shift_held_never_shows_the_short_toolbar() {
    let mut h = in_general();
    let point = |h: &Harness, key: &str| h.rt.find(key).unwrap();
    let (x, y) = point(&h, "msg-3002");
    h.rt.pointer_move(x, y);
    hold_shift(&mut h, true);
    assert!(h.rt.find("tap-3005-0").is_none());
    let (x, y) = point(&h, "msg-3005");
    h.rt.pointer_move(x, y);
    assert!(h.rt.find("quick-delete-3005").is_some());
    hold_shift(&mut h, false);
    assert!(h.rt.find("tap-3005-0").is_some());
}

#[test]
fn shift_actions_say_what_they_do() {
    let mut h = in_general();
    let (x, y) = h.rt.find("msg-3005").unwrap();
    h.rt.pointer_move(x, y);
    hold_shift(&mut h, true);
    h.rt.frame(0.5);
    let held = |h: &mut Harness| {
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        h.rt.physical_input(rune::PhysicalInput::Key {
            key: rune::PhysicalKeyCode::ShiftLeft,
            mods: shift,
            pressed: true,
            repeat: true,
            text: None,
            consumed_mods: Mods::default(),
        });
        h.rt.frame(0.03);
    };
    for (key, says) in [
        ("quick-id-3005", "Copy message ID"),
        ("quick-link-3005", "Copy message link"),
        ("quick-delete-3005", "Delete right away"),
    ] {
        let (x, y) = h.rt.find(key).unwrap();
        h.rt.pointer_move(x, y);
        for _ in 0..3 {
            held(&mut h);
        }
        assert_eq!(h.rt.help_tooltip().map(|(text, _)| text), Some(says));
    }
}

#[test]
fn deleting_with_shift_does_not_ask_first() {
    let mut h = in_general();
    let (x, y) = h.rt.find("msg-3002").unwrap();
    h.rt.pointer_move(x, y);
    hold_shift(&mut h, true);
    h.click("quick-delete-3002");
    assert!(client(&h).confirm.is_none());
    h.frames_until(|rt| rt.find("msg-3002").is_none());
}

#[test]
fn your_own_profile_says_what_you_are_playing() {
    let mut h = in_general();
    h.change(|state| {
        let game = json!({"application_id": "77", "name": "Test Game", "executables": []});
        state
            .games
            .observe(serde_json::from_value(game).unwrap(), 0)
    });
    let me = client(&h).snapshot.me.as_ref().unwrap().id;
    h.change(|state| state.open_profile(me, Spot::default().into()));
    h.frames_until(|rt| rt.find("profile").is_some());
    let shown = h.texts();
    assert!(shown.iter().any(|text| text == "Playing"));
    assert!(shown.iter().any(|text| text == "Test Game"));
}

#[test]
fn a_thread_started_on_a_message_is_shown_under_it() {
    let mut h = in_general();
    h.right_click("msg-3002");
    h.click("thread-3002");
    h.frames_until(|rt| {
        rt.state
            .client()
            .is_some_and(|client| client.channel == Some(ChannelId::new(3002)))
    });

    h.change(|state| state.select_channel(ChannelId::new(2101)));
    h.frames_until(|rt| rt.find("msg-3002").is_some());
    h.right_click("msg-3002");
    assert!(h.rt.find("reply-3002").is_some());
    assert!(h.rt.find("thread-3002").is_none());
    h.change(State::close_message_menu);
    fake(&h).dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "9995", "channel_id": "3002", "type": 4, "content": "Tea", "timestamp": "",
            "author": {"id": "1002", "username": "grace", "global_name": "Grace"},
        }),
    );
    h.frames_until(|rt| {
        let channel = rt
            .state
            .client()
            .unwrap()
            .snapshot
            .channel
            .as_ref()
            .unwrap();
        let mut threads = channel
            .messages
            .iter()
            .filter_map(|item| item.thread.as_ref());
        let latest = threads.next().and_then(|thread| thread.latest.as_ref());
        latest.is_some_and(|reply| reply.text == "changed the channel name: Tea")
    });
    h.click("open-thread-3002");
    assert_eq!(client(&h).channel, Some(ChannelId::new(3002)));
}

#[test]
fn an_unsent_message_waits_in_its_channel_with_its_files_and_reply() {
    let mut h = in_general();
    h.change(|state| {
        state.stage_image(vec![1, 2, 3]);
        state.reply_to(MessageId::new(3005));
    });
    h.change(|state| state.select_channel(ChannelId::new(2102)));
    assert!(client(&h).files.is_empty());
    assert_eq!(client(&h).draft, Draft::Message);

    h.change(|state| state.select_channel(ChannelId::new(2101)));
    assert_eq!(client(&h).files.len(), 1);
    assert!(client(&h).files[0].preview.is_some());
    assert!(matches!(client(&h).draft, Draft::Reply { id, .. } if id == MessageId::new(3005)));

    h.change(State::send);
    h.frames_until(|rt| rt.state.client().unwrap().uploading == 0);
    h.change(|state| state.select_channel(ChannelId::new(2102)));
    h.change(|state| state.select_channel(ChannelId::new(2101)));
    assert!(client(&h).files.is_empty());
    assert_eq!(client(&h).draft, Draft::Message);
}

#[test]
fn leaving_while_editing_keeps_files_but_not_the_edit() {
    let mut h = in_general();
    h.change(|state| {
        state.stage_image(vec![1, 2, 3]);
        state.start_edit(MessageId::new(3002));
    });
    h.change(|state| state.select_channel(ChannelId::new(2102)));
    h.change(|state| state.select_channel(ChannelId::new(2101)));
    assert_eq!(client(&h).files.len(), 1);
    assert_eq!(client(&h).draft, Draft::Message);
    assert!(client(&h).composer.text.is_empty());
}

fn arrives(h: &mut Harness, id: &str, content: &str) {
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        serde_json::json!({
            "id": id, "channel_id": "2101", "content": content, "timestamp": "",
            "author": {"id": "1002", "username": "grace"},
        }),
    );
    let key = format!("msg-{id}");
    h.frames_until(|rt| rt.find(&key).is_some());
    h.rt.frame(0.0);
}

fn unread(h: &Harness) -> bool {
    let cache = client(h).session.cache();
    cache.is_unread(cache.channel(ChannelId::new(2101)).unwrap())
}

#[test]
fn messages_that_arrive_while_the_window_is_in_the_background_are_marked_new() {
    let mut h = in_general();
    h.change(|state| {
        state.last_input = Some(std::time::Instant::now());
        state.scrolled_to_bottom(true);
    });
    arrives(&mut h, "9001", "while you watch");
    assert!(h.rt.find("new-9001").is_none());
    assert!(!unread(&h));

    h.change(|state| state.window_focus(false));
    arrives(&mut h, "9002", "while you are away");
    arrives(&mut h, "9003", "still away");
    assert!(h.rt.find("new-9002").is_some());
    assert!(h.rt.find("new-9003").is_none());
    assert!(unread(&h));

    h.change(|state| state.window_focus(true));
    h.frames_until(|rt| {
        let cache = rt.state.client().unwrap().session.cache();
        !cache.is_unread(cache.channel(ChannelId::new(2101)).unwrap())
    });
    assert!(h.rt.find("new-9002").is_some());

    h.change(|state| {
        state.client_mut().unwrap().composer = rune::TextEdit::new("back");
        state.send();
    });
    h.frames_until(|rt| rt.find("new-9002").is_none());
}

#[test]
fn names_in_a_join_message_open_that_persons_card() {
    let mut h = in_general();
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        serde_json::json!({
            "id": "9001", "channel_id": "2101", "content": "", "timestamp": "", "type": 7,
            "author": {"id": "1003", "username": "linus", "bot": true},
            "actor": {"id": "1002", "username": "grace"},
        }),
    );
    h.frames_until(|rt| rt.find("msg-9001").is_some());
    let row = client(&h)
        .snapshot
        .channel
        .as_ref()
        .unwrap()
        .messages
        .last()
        .unwrap();
    assert_eq!(row.content, "Grace added linus to the server.");
    let people: Vec<(&str, u64)> = row
        .formatted
        .people
        .iter()
        .map(|person| (&row.content[person.start..person.end], person.id.get()))
        .collect();
    assert_eq!(people, [("Grace", 1002), ("linus", 1003)]);
}

#[test]
fn a_channel_opens_at_its_newest_message() {
    let mut h = Harness::demo();
    h.rt.set_viewport((720.0, 320.0), 1.0);
    h.frames_until(connected);
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        serde_json::json!({
            "id": "9001", "channel_id": "2101", "content": "first thing you hear", "timestamp": "",
            "author": {"id": "1002", "username": "grace"},
        }),
    );
    h.frames_until(|rt| {
        let cache = rt.state.client().unwrap().session.cache();
        cache.messages(ChannelId::new(2101)).is_some()
    });
    let shows = |h: &mut Harness, key: &str| {
        for _ in 0..5 {
            h.rt.frame(0.2);
        }
        h.rt.find(key)
            .is_some_and(|(_, y)| (80.0..240.0).contains(&y))
    };
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    assert!(shows(&mut h, "msg-9001"));

    for up in [60.0, 150.0, 5000.0] {
        let (x, y) = h.rt.find("msg-9001").unwrap();
        h.rt.wheel(x, y, up);
        h.rt.frame(0.2);
        assert!(!client(&h).at_bottom);
        h.change(|state| state.select_channel(ChannelId::new(2102)));
        h.frames_until(|rt| {
            let view = rt.state.client().unwrap().snapshot.channel.as_ref();
            view.is_some_and(|view| view.id == ChannelId::new(2102) && view.history_loaded)
        });
        assert!(shows(&mut h, "msg-3203"));
        h.change(|state| state.select_channel(ChannelId::new(2101)));
        assert!(shows(&mut h, "msg-9001"));
    }
}

#[test]
fn sending_from_further_up_goes_down_to_the_new_message() {
    let mut h = in_general();
    h.rt.set_viewport((720.0, 320.0), 1.0);
    h.rt.frame(0.2);
    let (x, y) = h.rt.find("msg-3005").unwrap();
    h.rt.wheel(x, y, 5000.0);
    h.rt.frame(0.2);
    assert!(!client(&h).at_bottom);
    h.change(|state| {
        state.client_mut().unwrap().composer = rune::TextEdit::new("down here");
        state.send();
    });
    h.frames_until(|rt| rt.state.client().unwrap().at_bottom);
    assert!(h.texts().iter().any(|text| text == "down here"));
}

#[test]
fn the_send_button_leaves_the_message_box_ready_to_type() {
    let mut h = in_general();
    h.click("composer");
    h.change(|state| state.composer_field().insert("one"));
    h.click("send-button");
    h.rt.frame(0.0);
    assert!(client(&h).composer.text.is_empty());
    assert!(client(&h).composer.focused);
}

#[test]
fn pressing_the_edge_of_the_message_box_starts_typing() {
    let mut h = in_general();
    h.rt.frame(0.5);
    let elements = h.rt.elements();
    let place = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("composer-box"))
        .unwrap()
        .rect;
    h.change(|state| state.composer_field().focused = false);
    let [x, y, w, _] = place;
    h.rt.pointer_down(x + w / 2.0, y + 4.0);
    h.rt.pointer_up(x + w / 2.0, y + 4.0);
    h.rt.frame(0.0);
    assert!(client(&h).composer.focused);
}

#[test]
fn the_message_box_lines_up_with_the_user_panel_whatever_the_channel_is_called() {
    let mut h = in_general();
    let edges = |h: &Harness, key: &str| {
        let found = h.rt.elements().into_iter();
        let mut found = found.filter(|element| element.key.as_deref() == Some(key));
        let [_, top, _, bottom] = found.next().unwrap().target;
        (top.round(), bottom.round())
    };
    let panel = edges(&h, "user-panel");
    assert_eq!(edges(&h, "composer-box"), panel);
    h.change(|state| {
        let client = state.client_mut().unwrap();
        let channel = client.snapshot.channel.as_mut().unwrap();
        channel.placeholder = "Message a thread with a very long name ".repeat(6);
    });
    h.rt.frame(0.0);
    assert_eq!(edges(&h, "composer-box"), panel);
}

#[test]
fn a_scroll_bar_shows_only_under_the_pointer_and_when_something_is_hidden() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("composer-box").is_some());
    let shown = |h: &Harness, area: &str| {
        let inside = format!("{area}-scroll-area/scroll-bar");
        let mut elements = h.rt.elements().into_iter();
        let bar = elements.find(|element| element.path.ends_with(&inside));
        let bar = bar.unwrap();
        bar.opacity > 0.0 && bar.rect[3] > 0.0
    };
    let channels = crate::state::video::CHANNELS;
    let point_at = |h: &mut Harness, key: &str| {
        let (x, y) = h.rt.find(key).unwrap();
        h.rt.pointer_move(x, y);
        h.rt.frame(0.1);
        h.rt.frame(0.1);
    };
    point_at(&mut h, "channel-2101");
    assert!(!shown(&h, channels), "every channel fits");

    h.rt.set_viewport((1200.0, 300.0), 1.0);
    h.rt.frame(0.0);
    point_at(&mut h, "channel-2101");
    assert!(shown(&h, channels));
    assert!(!shown(&h, "rail-scroll"));
    point_at(&mut h, "composer-box");
    assert!(!shown(&h, channels), "the pointer left");
}

#[test]
fn time_tags_are_written_out() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("composer-box").is_some());
    let soon = unix_ms() / 1000 + 2 * 86_400 + 60;
    let replay = h.state().backend.replay.as_ref().unwrap();
    replay.dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "9990", "channel_id": "2101", "timestamp": "",
            "content": format!("starts <t:{soon}:R> sharp"),
            "author": {"id": "1002", "username": "grace"},
        }),
    );
    h.frames_until(|rt| rt.find("msg-9990").is_some());
    let texts = h.texts();
    assert!(
        texts.iter().any(|text| text == "starts in 2 days sharp"),
        "{texts:?}"
    );
}

#[test]
fn pointing_at_a_time_says_the_full_date() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("composer-box").is_some());
    let says = |h: &mut Harness, x: f32, y: f32| {
        h.rt.pointer_move(x, y);
        for _ in 0..5 {
            h.rt.frame(0.2);
        }
        let shown = h.rt.help_tooltip().map(|(text, _)| text.to_owned());
        h.rt.pointer_move(1.0, 1.0);
        h.rt.frame(1.0);
        shown
    };
    let at = 1_796_164_200;
    let replay = h.state().backend.replay.as_ref().unwrap();
    replay.dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "9990", "channel_id": "2101", "timestamp": "",
            "content": format!("<t:{at}:d> it is"),
            "author": {"id": "1002", "username": "grace"},
        }),
    );
    h.frames_until(|rt| rt.find("msg-9990").is_some());
    h.rt.frame(0.5);
    h.rt.frame(0.0);
    let find = |h: &Harness, wanted: &str| {
        let elements = h.rt.elements();
        let found = elements
            .iter()
            .find(|element| element.text.as_deref() == Some(wanted));
        found.unwrap().rect
    };
    let message = h.state().client().unwrap();
    let message = message
        .message(discidium_core::model::MessageId::new(9990))
        .unwrap()
        .clone();
    let [x, y, w, height] = find(&h, &message.formatted.text);
    let full = h.state().client().unwrap().today().moment(at * 1000).full;
    assert_eq!(says(&mut h, x + 10.0, y + height / 2.0), Some(full));
    assert_eq!(says(&mut h, x + w - 2.0, y + height / 2.0), None);
    let [x, y, w, height] = find(&h, &message.time.label);
    assert_eq!(
        says(&mut h, x + w / 2.0, y + height / 2.0),
        Some(message.time.full)
    );
}
