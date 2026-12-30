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
    let mut draw = |h: &mut Harness, name: &str| {
        for (width, height) in [(1200, 760), (720, 480)] {
            h.rt.pointer_move(1.0, 1.0);
            layout(h, (width as f32, height as f32));
            let target = Offscreen::new(&gpu.device, width, height);
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut h.rt);
            write_png(
                &output.join(format!("{name}-{width}.png")),
                width,
                height,
                &target.read(&gpu.device),
            )
            .unwrap();
        }
    };

    let mut h = Harness::demo();
    h.frames_until(|rt| rt.find("friend-1001").is_some());
    draw(&mut h, "friends");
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
    draw(&mut gallery::mixed(), "attachments");
    let mut h = voice::in_lounge();
    h.change(|s| s.change_settings(|settings| settings.voice.push_to_talk = true));
    h.frames_until(|rt| rt.state.picture(Feed::Camera(UserId::new(1001))).is_some());
    draw(&mut h, "call");
    let fake = broadcast::display().picker_kind(rune::ScreenPickerKind::InApp);
    let _guard = fake.install();
    h.click("share-screen");
    h.frames_until(|rt| rt.find("capture-source-0").is_some());
    h.click("capture-source-0");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    draw(&mut h, "preview");
    h.click("capture-start");
    h.frames_until(|rt| {
        rt.state
            .broadcast
            .active(crate::state::broadcast::Kind::Screen)
    });
    h.click("share-camera");
    draw(&mut h, "camera-warning");
}
