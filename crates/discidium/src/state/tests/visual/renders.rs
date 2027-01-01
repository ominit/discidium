use discidium_core::Feed;
use discidium_core::model::UserId;
use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer, write_png};

use super::*;

#[test]
#[ignore = "writes reference images with a local GPU"]
fn render_demo_screens() {
    let gpu = Gpu::test_headless().unwrap();
    let output = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/demo-screens");
    std::fs::create_dir_all(&output).unwrap();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let fake = broadcast::chooser::sources();
    let mut frames = std::collections::HashMap::<_, (_, _, Vec<u8>)>::new();
    let mut draw = |h: &mut Harness, name: &str| {
        let sample = match name {
            "audio-off" | "audio-device" => "preview",
            _ => name,
        };
        if let Some((w, h, bgra)) = frames.get(sample) {
            assert_eq!(fake.push_bgra_frame(*w, *h, bgra).unwrap(), 1);
        }
        let desktop = matches!(name, "image-actions" | "image-square" | "image-viewer")
            .then_some([(1920, 1080), (2560, 1440)]);
        for (width, height) in [(1200, 760), (720, 480)]
            .into_iter()
            .chain(desktop.into_iter().flatten())
        {
            h.rt.pointer_move(1.0, 1.0);
            layout(h, (width as f32, height as f32));
            if name == "narrow-call-hover" {
                h.point_at("call-line");
                h.rt.frame(0.5);
                h.rt.frame(0.5);
            }
            if matches!(name, "narrow-name" | "narrow-long-name") {
                h.point_at("status-picker");
                h.rt.frame(0.3);
            }
            if name == "music-hover" {
                h.point_at("music-track");
                h.rt.frame(0.3);
            }
            if name == "image-square" {
                h.click("lightbox-size");
                h.rt.frame(0.5);
            }
            if matches!(name, "image-actions" | "image-square") {
                let [left, top, w, h1] = area(h, "lightbox-image").unwrap();
                h.rt.pointer_down(left + w * 0.37, top + h1 * 0.5);
                h.rt.frame(0.0);
                assert!(h.rt.find("lightbox-lens").is_some());
            }
            if name == "long-name" {
                h.point_at("channel-2110");
                for _ in 0..5 {
                    h.rt.frame(0.2);
                }
                assert!(h.rt.help_tooltip().is_some());
            }
            if name == "threads" {
                threads::preview(h);
                h.rt.frame(0.3);
            }
            if matches!(name, "own-stream" | "focused-stream") {
                h.point_at("tile-stream-1000");
                h.rt.frame(0.25);
            }
            let target = Offscreen::new(&gpu.device, width, height);
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut h.rt);
            let pixels = target.read(&gpu.device);
            write_png(
                &output.join(format!("{name}-{width}.png")),
                width,
                height,
                &pixels,
            )
            .unwrap();
            if matches!(name, "image-actions" | "image-square") {
                h.rt.pointer_up(1.0, 1.0);
            }
            if width == 1200 {
                let id = match name {
                    "call" => "source:0",
                    "attachments" => "source:2",
                    "chat" => "source:3",
                    "friends" => "source:4",
                    _ => continue,
                };
                if matches!(name, "call" | "attachments") {
                    let key = if name == "call" {
                        "preview"
                    } else {
                        "preview-window"
                    };
                    let mut bgra = pixels.clone();
                    for pixel in bgra.as_chunks_mut::<4>().0 {
                        pixel.swap(0, 2);
                    }
                    frames.insert(key, (width, height, bgra));
                }
                fake.set_thumbnail(id, rune::Pixels::from_rgba(width, height, pixels));
            }
        }
    };

    let mut h = Harness::demo();
    h.frames_until(|rt| rt.find("friend-1001").is_some());
    draw(&mut h, "friends");
    h.change(|s| s.toggle_plugin(DND_IDLE));
    h.click("status-picker");
    h.click("user-status");
    draw(&mut h, "status-menu");
    h.change(|s| {
        s.close_user_card();
        s.toggle_plugin(DND_IDLE);
    });
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    draw(&mut h, "chat");
    h.click("open-settings");
    h.click("settings-shortcuts");
    draw(&mut h, "shortcuts");
    layout(&mut h, (1200.0, 760.0));
    h.click("settings-voice");
    h.click("push-to-talk");
    assert!(h.rt.find("talk-key").is_some());
    draw(&mut h, "voice");
    let badge = {
        let mut gallery = gallery::mixed();
        let url = "https://example.invalid/studio.png";
        gallery.change(|s| s.images.request(url, 22.0));
        gallery.frames_until(|rt| {
            rt.state
                .images
                .get(url)
                .is_some_and(|image| image.is_ready())
        });
        draw(&mut gallery, "attachments");
        gallery.change(|s| {
            let message = s.client().unwrap().message(MessageId::new(3170)).unwrap();
            let image = message.attachments[0].full.clone().unwrap();
            s.images.expect(&image.url, image.longest());
            s.images.loaded(
                image.url.clone(),
                std::fs::read(output.join("chat-1200.png")).unwrap(),
            );
            s.images.get(&image.url).unwrap().wait().unwrap();
        });
        gallery.click("file-3170-0");
        draw(&mut gallery, "image-viewer");
        gallery.click("lightbox-lens-button");
        draw(&mut gallery, "image-actions");
        gallery.click("lightbox-square");
        gallery.click("lightbox-zoom-out");
        gallery.click("lightbox-zoom-out");
        draw(&mut gallery, "image-square");
        gallery.state().images.get(url).unwrap().pixels().clone()
    };
    draw(&mut threads::demo(), "threads");
    {
        let mut members = in_general();
        members.click("channel-2110");
        members.frames_until(|rt| rt.find("msg-3102").is_some());
        servers::fake(members.state()).dispatch(
            "THREAD_MEMBER_LIST_UPDATE",
            json!({
                "guild_id": "2000",
                "thread_id": "2110",
                "members": [{"user_id": "1001"}, {"user_id": "1002"}, {"user_id": "1000"}],
            }),
        );
        members.frames_until(|rt| rt.find("member-1001").is_some());
        draw(&mut members, "thread-members");
    }
    {
        let mut accounts = in_general();
        accounts.change(|s| {
            for (name, kind) in [("Ada", AccountKind::User), ("Build bot", AccountKind::Bot)] {
                s.windows.parked_mut().push(
                    SavedAccount {
                        account: Account {
                            kind,
                            token: format!("demo-{name}"),
                        },
                        name: Some(name.to_owned()),
                        picture: None,
                    }
                    .into(),
                );
            }
        });
        accounts.click("status-picker");
        accounts.click("user-accounts");
        draw(&mut accounts, "account-windows");
    }
    let (mut h, _) = channels::long_names();
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    draw(&mut h, "long-name");
    drop(h);
    let mut h = Harness::demo();
    h.frames_until(|rt| rt.find("channel-5000").is_some());
    h.click("channel-5000");
    h.click("start-call");
    h.frames_until(|rt| rt.state.call_screen.since.is_some());
    draw(&mut h, "dm-call");
    drop(h);
    let mut h = broadcast::chooser::nitro_call();
    h.change(|s| s.change_settings(|settings| settings.voice.push_to_talk = true));
    h.frames_until(|rt| rt.state.picture(Feed::Camera(UserId::new(1001))).is_some());
    draw(&mut h, "call");
    let _guard = fake.install();
    h.click_call_button("share-screen");
    h.frames_until(|rt| rt.find("capture-thumbnail-0").is_some());
    draw(&mut h, "sources");
    h.click("capture-source-2");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    h.change(|s| {
        let (send, receive) = std::sync::mpsc::channel();
        send.send(Some((
            crate::stream_audio::App {
                pid: 10,
                name: "Studio".to_owned(),
            },
            Some(badge),
        )))
        .unwrap();
        s.broadcast.chooser.as_mut().unwrap().window_audio = Some(receive);
    });
    h.frames_until(|rt| rt.find("share-app-10").is_some());
    broadcast::chooser::audio_list(&mut h);
    h.change(|s| {
        s.broadcast.chooser.as_mut().unwrap().outputs.apps[0].name = "Studio".to_owned();
    });
    assert!(h.rt.find("capture-app-icon").is_some());
    draw(&mut h, "preview-window");
    h.click("share-app-self");
    draw(&mut h, "preview-media");
    h.click("capture-back");
    h.frames_until(|rt| rt.find("capture-source-0").is_some());
    h.click("capture-source-0");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    h.click("capture-1440p");
    h.click("capture-60 FPS");
    broadcast::chooser::audio_list(&mut h);
    h.click("share-mode-off");
    draw(&mut h, "audio-off");
    #[cfg(any(windows, target_os = "linux"))]
    {
        h.change(|s| {
            s.edit_stream_audio(|outputs| {
                outputs.devices = ["Headphones", "Speakers", "HDMI monitor"]
                    .into_iter()
                    .map(|name| rune::media::AudioOutputDevice::new(name, name, false, 2, 48_000))
                    .collect();
            });
        });
        h.click("share-mode-device");
        h.click("share-output-1");
        draw(&mut h, "audio-device");
    }
    h.click("share-mode-exclude");
    h.click("share-app-20");
    draw(&mut h, "preview");
    h.click("capture-start");
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .session
            .broadcast()
            .is_some_and(|stream| stream.stage == discidium_core::StreamStage::Live)
    });
    draw(&mut h, "own-stream");
    h.change(|s| {
        s.change_settings(|settings| {
            settings.sidebar_width = 180;
            settings.game_button = true;
        });
    });
    draw(&mut h, "narrow-call");
    draw(&mut h, "narrow-call-hover");
    draw(&mut h, "narrow-name");
    let rename = |h: &mut Harness, name: &'static str| {
        h.change(move |s| {
            s.client_mut().unwrap().snapshot.me.as_mut().unwrap().name = name.to_owned();
        });
    };
    rename(&mut h, "Robin Longname");
    draw(&mut h, "narrow-long-name");
    h.change(|s| {
        let game = json!({"application_id": "77", "name": "Stack", "executables": []});
        let started = unix_ms() - 754_000;
        s.games
            .observe(serde_json::from_value(game).unwrap(), started);
    });
    draw(&mut h, "narrow-game");
    h.change(|s| s.receive(Inbox::RunningGame(None)));
    rename(&mut h, "You");
    h.change(|s| {
        s.change_settings(|settings| settings.sidebar_width = crate::settings::SIDEBAR_WIDTH)
    });
    h.click("tile-stream-1000");
    draw(&mut h, "focused-stream");
    h.click_call_button("share-settings");
    h.frames_until(|rt| rt.find("capture-cursor").is_some());
    broadcast::chooser::audio_list(&mut h);
    draw(&mut h, "stream-settings");
    h.click("capture-close");
    h.click_call_button("share-camera");
    draw(&mut h, "camera-warning");
    drop(h);
    let mut song = music::playing();
    draw(&mut song, "music");
    let _commands = music::with_controls(&mut song, true);
    draw(&mut song, "music-hover");
    drop(song);
    let mut lists = music::listening_friend();
    draw(&mut lists, "friends-music");
    music::start_game(&mut lists);
    draw(&mut lists, "friends-both");
    layout(&mut lists, (1200.0, 760.0));
    lists.click("guild-2000");
    lists.frames_until(|rt| rt.find("member-1001").is_some());
    draw(&mut lists, "members-music");
    lists.change(|state| state.open_profile(UserId::new(1001), Spot { x: 265.0, y: 50.0 }.into()));
    lists.frames_until(|rt| {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Night Drive"))
    });
    draw(&mut lists, "profile-music");
}
