use discidium_core::model::UserId;
use discidium_core::voice::Status;
use discidium_core::{Feed, StreamStage};

use crate::chat::{Chat, FRAME};

const CAMERA: Feed = Feed::Camera(UserId::new(1001));
const STREAM: Feed = Feed::Stream(UserId::new(1002));

fn call(watching: bool) -> Result<Chat, Box<dyn std::error::Error>> {
    let mut chat = Chat::open()?;
    chat.click(if watching {
        "live-1002"
    } else {
        "channel-2201"
    })?;
    chat.until("call with video", |ui| {
        ui.state
            .call_here()
            .is_some_and(|call| call.status == Status::Connected)
            && ui.state.picture(CAMERA).is_some()
            && (!watching
                || (ui.state.picture(STREAM).is_some()
                    && ui
                        .state
                        .watched()
                        .is_some_and(|stream| stream.stage == StreamStage::Live)))
    })?;
    chat.settle();
    Ok(chat)
}

fn steady(chat: &mut Chat) {
    chat.measure_frames(4, |chat| {
        for _ in 0..120 {
            chat.ui.frame(FRAME);
        }
    });
    assert_eq!(
        chat.ui.state.call_here().map(|c| c.status),
        Some(Status::Connected)
    );
}

#[test]
fn idle_on_call_stage() {
    let mut chat = call(false).unwrap();
    steady(&mut chat);
    assert!(chat.ui.state.picture(CAMERA).is_some());
    assert!(chat.ui.find("tile-camera-1001").is_some());
}

#[test]
fn watching_stream_on_call_stage() {
    let mut chat = call(true).unwrap();
    steady(&mut chat);
    assert!(chat.ui.state.picture(STREAM).is_some());
    assert_eq!(chat.ui.state.watched().unwrap().stage, StreamStage::Live);
    assert!(chat.ui.find("stop-watching").is_some());
}

#[test]
fn minimized_while_watching_stream() {
    let mut chat = call(true).unwrap();
    chat.ui.set_live_visible(false);
    chat.settle();
    steady(&mut chat);
    assert!(chat.ui.state.picture(CAMERA).is_none());
    assert!(chat.ui.state.picture(STREAM).is_none());
    assert_eq!(chat.ui.state.watched().unwrap().stage, StreamStage::Live);
}
