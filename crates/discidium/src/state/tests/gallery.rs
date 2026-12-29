use super::*;

fn chat_with(attachments: serde_json::Value) -> Harness {
    let mut h = Harness::with_pictures();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "3170", "channel_id": "2101", "content": "", "timestamp": "2026-11-30T18:05:00Z",
            "author": {"id": "1001", "username": "ada", "global_name": "Ada", "avatar": "ada"},
            "attachments": attachments,
        }),
    );
    h.frames_until(|rt| rt.find("file-3170-0").is_some());
    h
}

fn picture(id: u64, name: &str, width: u32, height: u32) -> serde_json::Value {
    json!({
        "id": id.to_string(), "filename": name, "size": 5000,
        "url": format!("https://example.invalid/{name}"),
        "content_type": "image/png", "width": width, "height": height,
    })
}

pub(super) fn mixed() -> Harness {
    chat_with(json!([
        picture(1, "landscape.png", 1600, 900),
        {
            "id": "2", "filename": "notes.txt", "size": 1200,
            "url": "https://example.invalid/notes.txt", "content_type": "text/plain",
        },
        picture(3, "SPOILER_map.png", 600, 1200),
        picture(4, "portrait.png", 800, 1000),
    ]))
}

#[test]
fn mixed_attachments_keep_the_original_lightbox_indices() {
    let mut h = mixed();
    let [left, top, width, height] = area(&h, "file-3170-0").unwrap();
    let [right, y, w, h1] = area(&h, "file-3170-2").unwrap();
    let [x, bottom, w2, h2] = area(&h, "file-3170-3").unwrap();
    assert!(right > left + width && width > w);
    assert_eq!((right, w), (x, w2));
    assert_eq!(top, y);
    assert!(bottom > y + h1);
    assert!((bottom + h2 - (top + height)).abs() < 1.0);
    let [_, file_y, _, _] = area(&h, "file-3170-1").unwrap();
    assert!(file_y >= top + height);

    h.click("file-3170-2");
    assert!(h.state().client().unwrap().lightbox.is_none());
    let [_, revealed_top, _, _] = area(&h, "file-3170-0").unwrap();
    assert_eq!(area(&h, "file-3170-2"), Some([right, revealed_top, w, h1]));
    for (index, name, size) in [
        (2, "SPOILER_map.png", (280, 560)),
        (3, "portrait.png", (448, 560)),
        (0, "landscape.png", (960, 540)),
    ] {
        h.click(&format!("file-3170-{index}"));
        let picture = h.state().client().unwrap().lightbox.as_ref().unwrap();
        assert_eq!(picture.name, name);
        assert_eq!((picture.image.width, picture.image.height), size);
        h.change(State::close_lightbox);
    }
}

#[test]
fn a_full_gallery_shrinks_with_the_chat_column() {
    let pictures: Vec<_> = (0..10)
        .map(|id| picture(id + 1, &format!("photo-{id}.png"), 1200, 900))
        .collect();
    let mut h = chat_with(json!(pictures));
    let [_, _, wide, _] = area(&h, "file-3170-0").unwrap();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.rt.frame(0.5);
    let [left, _, width, _] = area(&h, "chat").unwrap();
    let [_, _, narrow, _] = area(&h, "file-3170-0").unwrap();
    assert!(narrow < wide);
    let mut tiles: Vec<[f32; 4]> = Vec::new();
    for i in 0..10 {
        let [x, y, w, height] = area(&h, &format!("file-3170-{i}")).unwrap();
        assert!(x >= left && x + w <= left + width);
        assert!(w > 0.0 && height > 0.0);
        for &[x0, y0, w0, h0] in &tiles {
            assert!(x > x0 + w0 || y > y0 + h0);
        }
        tiles.push([x, y, w, height]);
    }
}

#[test]
fn a_single_image_scales_down_without_becoming_a_square() {
    let mut h = chat_with(json!([picture(1, "landscape.png", 1600, 900)]));
    let [_, _, width, height] = area(&h, "file-3170-0").unwrap();
    assert_eq!((width, height), (400.0, 225.0));
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.rt.frame(0.5);
    let [x, _, w, h1] = area(&h, "file-3170-0").unwrap();
    assert!(w < width && x + w <= 720.0);
    assert!((w * 9.0 / 16.0 - h1).abs() < 1.0);
}
