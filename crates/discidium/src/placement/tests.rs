use super::*;

fn normal() -> WindowPlacement {
    WindowPlacement {
        position: (-1730, 92),
        content_size: (1600, 1080),
        scale: 1.5,
        ..WindowPlacement::default()
    }
}

#[test]
fn reopening_maximized_keeps_the_normal_frame_and_requests_relocation_if_offscreen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("window.json");
    let mut placement = Placement::load(Some(path.clone()));
    placement.observe(normal());
    placement.observe(WindowPlacement {
        position: (-1920, 0),
        content_size: (1920, 1200),
        maximized: true,
        ..normal()
    });
    placement.observe(WindowPlacement {
        full_screen: true,
        content_size: (2560, 1600),
        ..normal()
    });
    placement.observe(WindowPlacement {
        minimized: true,
        content_size: (0, 0),
        ..normal()
    });
    assert!(!path.exists());
    placement.save();

    let app = crate::window(&Placement::load(Some(path)));
    assert_eq!(
        app.placement.initial_placement,
        Some(WindowPlacement {
            maximized: true,
            ..normal()
        })
    );
    assert_eq!(
        app.placement.offscreen_placement,
        OffscreenPlacement::ClampToNearest
    );
    assert_eq!(app.spec.min_size, Some(MIN_SIZE));
}

#[test]
fn the_system_restore_frame_follows_a_maximized_window_to_another_display() {
    let mut saved = Saved::default();
    saved.observe(normal());
    saved.observe(WindowPlacement {
        position: (0, 0),
        content_size: (2560, 1440),
        scale: 2.0,
        maximized: true,
        restore: Some(((122, 48), (1920, 1200))),
        ..WindowPlacement::default()
    });
    let restored = saved.positioned().unwrap();
    assert_eq!(restored.position, (122, 48));
    assert_eq!(restored.logical_content_size(), (960.0, 600.0));
    assert!(restored.maximized);
    saved.observe(normal());
    assert_eq!(saved.positioned(), Some(normal()));
}

#[test]
fn without_native_coordinates_the_last_windowed_size_is_in_logical_points() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("window.json");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut ui = crate::headless::open(crate::headless::offline(runtime.handle().clone()));
    ui.state.placement = Placement::load(Some(path.clone()));
    ui.set_viewport((970.0, 620.0), 2.0);
    ui.frame(0.0);
    ui.set_maximized(true);
    ui.set_viewport((1536.0, 900.0), 2.0);
    ui.frame(0.0);
    ui.set_full_screen(true);
    ui.set_maximized(false);
    ui.frame(0.0);
    ui.state.placement.save();

    let app = crate::window(&Placement::load(Some(path)));
    assert!(app.placement.initial_placement.is_none());
    assert!(app.open_as.maximizes());
    assert_eq!(app.spec.size, (970.0, 620.0));
}

#[test]
fn corrupt_and_undersized_frames_do_not_override_the_minimum_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("window.json");
    std::fs::write(&path, b"{").unwrap();
    let mut placement = Placement::load(Some(path));
    assert_eq!(placement.size(), DEFAULT_SIZE);
    placement.saved.normal = Some(Frame::Logical((420.0, 180.0)));
    assert_eq!(placement.size(), MIN_SIZE);
    placement.observe(WindowPlacement {
        content_size: (1000, 1240),
        scale: 2.0,
        ..normal()
    });
    let app = crate::window(&placement);
    let restored = app.placement.initial_placement.unwrap();
    assert_eq!(restored.position, normal().position);
    assert_eq!(restored.content_size, (0, 0));
    assert_eq!(app.spec.size, (MIN_SIZE.0, 620.0));
}
