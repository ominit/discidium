use super::*;

fn staged_image() -> (Harness, Vec<u8>) {
    let mut h = in_general();
    let rgba = [255, 0, 0, 255, 0, 0, 255, 255].repeat(128 * 32);
    let image = rune::ClipboardImage::from_rgba(128, 64, &rgba).unwrap();
    h.change(|s| {
        s.stage_image(image.png().to_vec());
        let id = s.client().unwrap().files[0].id;
        s.open_staged(id);
        let url = &s.client().unwrap().lightbox.as_ref().unwrap().image.url;
        s.images.get(url).unwrap().wait().unwrap();
    });
    h.rt.frame(0.5);
    (h, rgba)
}

#[test]
fn buttons_shortcut_and_menu_copy_the_image_not_the_zoomed_crop() {
    let (mut h, rgba) = staged_image();
    let clipboard = rune::clipboard::memory();
    h.rt.use_clipboard(&clipboard);
    let check = || {
        let content = clipboard.content().unwrap();
        let image = content.image().unwrap();
        assert_eq!(image.size(), (128, 64));
        assert_eq!(rune::image::png_rgba8(image.png()).unwrap().as_raw(), rgba);
        clipboard.set_text("not an image");
    };
    let (x, y) = h.point_at("lightbox-image");
    h.rt.pointer_down(x, y);
    h.rt.frame(0.0);
    assert!(h.rt.find("lightbox-lens").is_some());
    h.press(Key::Command('c'), Mods::CMD);
    check();
    h.rt.pointer_up(x, y);
    h.click("lightbox-lens-button");
    h.click("lightbox-zoom-in");
    h.click("lightbox-copy");
    check();
    h.right_click("lightbox-image");
    for key in ["lightbox-original", "lightbox-copy-link", "lightbox-save"] {
        assert!(h.rt.find(key).is_none());
    }
    h.click("lightbox-menu-copy");
    check();
    assert!(h.rt.find("lightbox-menu").is_none());
    assert!(h.rt.find("lightbox").is_some());
    clipboard.fail_writes(Some("busy"));
    h.click("lightbox-copy");
    h.rt.frame(0.0);
    assert_eq!(clipboard.text().unwrap().as_str(), "not an image");
    assert!(h.texts().iter().any(|text| text == "Copy failed"));
}

#[test]
fn lens_tracks_the_held_pointer_without_moving_the_image() {
    let (mut h, _) = staged_image();
    let initial = area(&h, "lightbox-image").unwrap();
    let [left, top, width, height] = initial;
    let check = |h: &Harness, x: f32, y: f32, zoom: f32| {
        assert_eq!(area(h, "lightbox-image"), Some(initial));
        let [l, t, w, h1] = area(h, "lightbox-lens").unwrap();
        assert_eq!(w, h1);
        assert!((l + w / 2.0 - x).abs() < 1.0);
        assert!((t + h1 / 2.0 - y).abs() < 1.0);
        let [l, t, w, h1] = area(h, "lightbox-detail").unwrap();
        assert_eq!([w, h1], [width * zoom, height * zoom]);
        assert!((l + (x - left) * zoom - x).abs() < 1.0);
        assert!((t + (y - top) * zoom - y).abs() < 1.0);
    };
    let (x, y) = (left + width * 0.25, top + height * 0.75);
    h.rt.pointer_down(x, y);
    h.rt.frame(0.0);
    check(&h, x, y, 3.0);
    let (x, y) = (x + 20.0, y - 12.0);
    h.rt.pointer_move(x, y);
    h.rt.frame(0.0);
    check(&h, x, y, 3.0);
    h.rt.wheel_event(rune::WheelEvent::new(0.0, 100.0).at(x, y));
    h.rt.frame(0.0);
    check(&h, x, y, 3.75);
    h.rt.pointer_up(x, y);
    h.rt.frame(0.0);
    assert!(area(&h, "lightbox-lens").is_none());
    assert_eq!(area(&h, "lightbox-image"), Some(initial));

    h.rt.pointer_down(x, y);
    h.rt.frame(0.0);
    check(&h, x, y, 3.75);
    h.rt.cancel_pointer();
    h.rt.frame(0.0);
    assert!(area(&h, "lightbox-lens").is_none());
}

#[test]
fn hovering_opens_the_lens_settings_and_pinning_keeps_them_open() {
    let (mut h, _) = staged_image();
    for window in [(720.0, 480.0), (1920.0, 1080.0)] {
        h.rt.set_viewport(window, 1.0);
        h.rt.frame(0.0);
        h.rt.frame(0.5);
        let image = area(&h, "lightbox-image").unwrap();
        assert!(h.rt.find("lightbox-settings").is_none());
        let (x, y) = h.point_at("lightbox-lens-button");
        h.frames_until(|rt| rt.find("lightbox-settings").is_some());
        let [left, top, w, h1] = area(&h, "lightbox-settings").unwrap();
        assert!(
            top > y && left < x && left + w <= window.0 && top + h1 <= window.1,
            "window {window:?}, button {x},{y}, panel {left},{top} {w}x{h1}"
        );
        assert_eq!(h.place("lightbox-lens-button"), (x, y));
        h.rt.pointer_move(x, top - 4.0);
        h.rt.frame(0.1);
        h.point_at("lightbox-size");
        h.rt.frame(0.5);
        h.click("lightbox-square");
        assert!(h.state().client().unwrap().image_view.square);
        h.click("lightbox-square");
        h.rt.pointer_move(10.0, 100.0);
        h.rt.frame(0.5);
        h.frames_until(|rt| rt.find("lightbox-settings").is_none());
        h.click("lightbox-lens-button");
        h.rt.pointer_move(10.0, 100.0);
        h.rt.frame(0.5);
        h.rt.frame(1.0);
        assert!(h.rt.find("lightbox-settings").is_some());
        assert_eq!(area(&h, "lightbox-image"), Some(image));
        h.click("lightbox-lens-button");
        h.rt.pointer_move(10.0, 100.0);
        h.frames_until(|rt| rt.find("lightbox-settings").is_none());
    }
}

#[test]
fn zoom_controls_adjust_the_lens_only() {
    let (mut h, _) = staged_image();
    let initial = area(&h, "lightbox-image");
    h.click("lightbox-lens-button");
    for (key, percentage) in [
        ("lightbox-zoom-in", "325%"),
        ("lightbox-zoom-out", "300%"),
        ("lightbox-zoom-out", "275%"),
        ("lightbox-reset", "300%"),
    ] {
        h.click(key);
        assert!(h.texts().iter().any(|text| text == percentage));
        assert_eq!(area(&h, "lightbox-image"), initial);
        assert!(area(&h, "lightbox-lens").is_none());
    }
}

fn slider_x([left, _, width, _]: [f32; 4], fraction: f32) -> f32 {
    let radius = 7.0;
    left + radius + (width - 2.0 * radius) * fraction
}

#[test]
fn dragging_zoom_snaps_to_fifty_percentage_point_stops() {
    let (mut h, _) = staged_image();
    h.click("lightbox-lens-button");
    let (_, y) = h.point_at("lightbox-zoom");
    let track = area(&h, "lightbox-zoom").unwrap();
    let x = |percent: f32| slider_x(track, (percent - 100.0) / 1500.0);
    h.rt.pointer_down(x(300.0), y);
    for (percent, zoom) in [(395.0, 4.0), (415.0, 4.0), (435.0, 4.5)] {
        h.rt.pointer_move(x(percent), y);
        h.rt.frame(0.0);
        assert_eq!(h.state().client().unwrap().image_view.zoom, zoom);
    }
    h.rt.pointer_up(x(435.0), y);
    h.rt.frame(0.0);
    assert!(h.texts().iter().any(|text| text == "450%"));
}

#[test]
fn lens_size_snaps_to_tens_and_keeps_both_endpoints() {
    let (mut h, _) = staged_image();
    h.rt.set_viewport((720.0, 485.0), 1.0);
    h.rt.frame(0.0);
    h.rt.frame(0.5);
    h.click("lightbox-lens-button");
    let (_, y) = h.point_at("lightbox-size");
    let track = area(&h, "lightbox-size").unwrap();
    let max = area(&h, "lightbox-viewport").unwrap()[3];
    assert_ne!(max % 10.0, 0.0);
    for (px, expected) in [(64.0, 64.0), (183.0, 180.0), (max, max), (267.0, 270.0)] {
        let x = slider_x(track, (px - 64.0) / (max - 64.0));
        h.rt.pointer_down(x, y);
        h.rt.pointer_up(x, y);
        h.rt.frame(0.0);
        assert_eq!(
            h.state().client().unwrap().image_view.lens_size,
            Some(expected)
        );
    }
    h.press(Key::Right, Mods::NONE);
    assert!(h.texts().iter().any(|text| text == "280 px"));
}

#[test]
fn sliders_change_magnification_and_size_independently_and_the_shape_switch_toggles() {
    let (mut h, _) = staged_image();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.rt.frame(0.0);
    h.rt.frame(0.5);
    let [left, _, width, _] = area(&h, "lightbox-tools").unwrap();
    assert!(left >= 0.0 && left + width <= 720.0);
    h.click("lightbox-lens-button");
    h.click("lightbox-zoom");
    assert!(h.texts().iter().any(|text| text == "850%"));
    h.press(Key::Right, Mods::NONE);
    assert!(h.texts().iter().any(|text| text == "875%"));
    h.click("lightbox-size");
    h.click("lightbox-square");
    assert!(h.state().client().unwrap().image_view.square);
    assert!(area(&h, "lightbox-lens").is_none());
    let (x, y) = h.point_at("lightbox-image");
    h.rt.pointer_down(x, y);
    h.rt.frame(0.0);
    let [_, _, w, h1] = area(&h, "lightbox-lens").unwrap();
    assert_eq!([w, h1], [260.0, 260.0]);
    let [_, _, w, h1] = area(&h, "lightbox-detail").unwrap();
    assert_eq!([w, h1], [128.0 * 8.75, 64.0 * 8.75]);
    h.rt.pointer_up(x, y);
    h.click("lightbox-square");
    assert!(!h.state().client().unwrap().image_view.square);
    h.click("lightbox-reset-size");
    h.rt.pointer_down(x, y);
    h.rt.frame(0.0);
    assert_eq!(area(&h, "lightbox-lens").unwrap()[2], 360.0);
    assert!(h.texts().iter().any(|text| text == "875%"));
}

#[test]
fn gallery_uses_the_decoded_aspect_ratio_instead_of_the_attachment_metadata() {
    let mut h = gallery::mixed();
    h.click("file-3170-0");
    h.frames_until(|rt| {
        let url = &rt
            .state
            .client()
            .unwrap()
            .lightbox
            .as_ref()
            .unwrap()
            .image
            .url;
        rt.state
            .images
            .get(url)
            .is_some_and(|image| image.is_ready())
    });
    h.rt.frame(0.5);
    let [_, _, w, h1] = area(&h, "lightbox-image").unwrap();
    assert_eq!(w, h1);
    let (x, y) = h.point_at("lightbox-image");
    h.rt.pointer_down(x, y);
    h.rt.frame(0.0);
    let [_, _, width, height] = area(&h, "lightbox-detail").unwrap();
    assert_eq!([width, height], [w * 3.0, h1 * 3.0]);
}

#[test]
fn the_viewer_refreshes_when_a_decode_finishes_without_user_input() {
    let mut h = in_general();
    let open = crate::snapshot::Lightbox::of_file("delayed".into(), "Picture".into());
    h.change(|s| {
        s.images.expect("delayed", open.image.longest());
        s.open_picture(open.clone());
    });
    h.rt.frame(0.5);
    h.rt.frame(0.5);
    assert!(!h.rt.state.lightbox_changed());
    let image = rune::ClipboardImage::from_rgba(128, 64, &vec![255; 128 * 64 * 4]).unwrap();
    h.rt.state
        .images
        .loaded("delayed".to_owned(), image.png().to_vec());
    h.state().images.get("delayed").unwrap().wait().unwrap();
    h.rt.frame(0.0);
    h.rt.frame(0.5);
    assert!(!h.rt.state.lightbox_changed());
    assert_eq!(area(&h, "lightbox-image").unwrap()[2..], [128.0, 64.0]);
    h.change(State::close_lightbox);
    h.rt.frame(0.5);
    h.change(|s| s.open_picture(open));
    h.rt.frame(0.5);
    assert_eq!(area(&h, "lightbox-image").unwrap()[2..], [128.0, 64.0]);
}

#[test]
fn a_delayed_full_image_keeps_the_preview_in_place_at_desktop_sizes() {
    let mut h = in_general();
    for (index, (width, height, scale)) in [
        (720.0, 480.0, 1.0),
        (1280.0, 720.0, 1.0),
        (1920.0, 1080.0, 1.0),
        (2560.0, 1440.0, 1.0),
        (1536.0, 864.0, 1.25),
    ]
    .into_iter()
    .enumerate()
    {
        h.rt.set_viewport((width, height), scale);
        h.rt.frame(0.5);
        let preview = format!("preview-{index}");
        let full = format!("full-{index}");
        h.change(|s| {
            s.images.expect(&preview, 400.0);
            s.images.loaded(
                preview.clone(),
                b"<svg xmlns='http://www.w3.org/2000/svg' width='800' height='448'/>".to_vec(),
            );
            s.images.get(&preview).unwrap().wait().unwrap();
            s.images.expect(&full, 960.0);
            s.open_picture(crate::snapshot::Lightbox {
                image: crate::snapshot::Preview {
                    url: full.clone(),
                    width: 960,
                    height: 539,
                    source: [1920, 1078],
                },
                name: "Landscape".into(),
                preview: Some(preview),
                original: Some("https://example.invalid/landscape".into()),
            });
        });
        h.rt.frame(0.5);
        let before = area(&h, "lightbox-image").unwrap();
        let tools = area(&h, "lightbox-tools").unwrap();
        let (x, y) = h.point_at("lightbox-image");
        h.rt.pointer_down(x, y);
        h.rt.frame(0.0);
        let lens = area(&h, "lightbox-lens").unwrap();
        assert!(!h.rt.state.lightbox_changed());
        h.rt.state.images.loaded(
            full.clone(),
            b"<svg xmlns='http://www.w3.org/2000/svg' width='1920' height='1078'/>".to_vec(),
        );
        let image = h.state().images.get(&full).unwrap();
        image.wait().unwrap();
        let decoded = image.id();
        assert_ne!(
            h.state().client().unwrap().image_view.selected,
            Some(decoded)
        );
        for dt in [0.0, 0.1, 0.5, 1.0] {
            h.rt.frame(dt);
            assert_eq!(area(&h, "lightbox-image"), Some(before), "{width} at {dt}");
            assert_eq!(
                h.state().client().unwrap().image_view.selected,
                Some(decoded)
            );
            assert_eq!(area(&h, "lightbox-tools"), Some(tools));
            assert_eq!(area(&h, "lightbox-lens"), Some(lens));
        }
        let [left, top, w, h1] = before;
        assert!(left >= 0.0 && top >= 0.0 && top + h1 <= height);
        if width >= 1920.0 {
            assert!(w > 1600.0);
        }
        assert!((left + w / 2.0 - width / 2.0).abs() < 1.0);
        let close = area(&h, "lightbox-close").unwrap();
        assert!(tools[0] + tools[2] <= close[0] && close[0] + close[2] <= width);
        assert!((tools[1] - close[1]).abs() < 1.0);
        assert!(tools[1] >= 0.0 && tools[1] + tools[3] <= height);
        h.rt.pointer_up(x, y);
        h.click("lightbox-close");
    }
}

#[test]
fn gallery_menu_uses_the_selected_attachment_and_escape_dismisses_only_the_menu() {
    let mut h = gallery::mixed();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.click("file-3170-0");
    h.click("lightbox-lens-button");
    h.click("lightbox-zoom-in");
    h.right_click("lightbox-image");
    h.press(Key::Escape, Mods::NONE);
    assert!(h.rt.find("lightbox-menu").is_none());
    assert!(h.rt.find("lightbox").is_some());
    h.click("lightbox-close");
    h.click("file-3170-3");
    assert!(h.rt.find("lightbox-settings").is_none());
    h.click("lightbox-lens-button");
    assert!(h.texts().iter().any(|s| s == "300%"));
    let clipboard = rune::clipboard::memory();
    h.rt.use_clipboard(&clipboard);
    h.right_click("lightbox-image");
    h.click("lightbox-copy-link");
    assert_eq!(
        clipboard.text().unwrap().as_str(),
        "https://example.invalid/portrait.png"
    );
    h.right_click("lightbox-image");
    h.click("lightbox-save");
    assert_eq!(
        h.rt.file_dialog().unwrap().1.file_name.as_deref(),
        Some("portrait.png")
    );
    h.rt.resolve_file_dialog(None).unwrap();
}
