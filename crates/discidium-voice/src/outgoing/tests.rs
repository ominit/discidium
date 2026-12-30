use super::*;

fn frame(time: u32, keyframe: bool) -> VideoFrame {
    VideoFrame {
        width: 640,
        height: 360,
        fps: 15,
        time,
        keyframe,
        data: vec![u8::from(!keyframe); 16],
    }
}

#[tokio::test]
async fn a_dropped_delta_invalidates_its_dependents() {
    let queue = Outgoing::default();
    assert!(!queue.send(frame(0, true)));
    queue.available(true);
    assert!(!queue.send(frame(1, false)));
    assert!(queue.send(frame(2, true)));
    assert!(queue.send(frame(3, false)));
    assert!(!queue.send(frame(4, false)));
    assert_eq!(queue.next().await, Some(frame(2, true)));
    assert_eq!(queue.next().await, Some(frame(3, false)));
    assert!(!queue.send(frame(5, false)));
    assert!(queue.send(frame(6, true)));
    assert_eq!(queue.next().await, Some(frame(6, true)));
}

#[tokio::test]
async fn stop_preempts_queued_frames_even_after_a_fast_restart() {
    let queue = Outgoing::default();
    queue.available(true);
    assert!(queue.send(frame(1, true)));
    assert!(queue.send(frame(2, false)));
    queue.stop();
    queue.stop();
    assert!(!queue.send(frame(3, false)));
    assert!(queue.send(frame(4, true)));
    assert_eq!(queue.next().await, None);
    assert_eq!(queue.next().await, Some(frame(4, true)));
}

#[tokio::test]
async fn reconnect_pli_and_resizing_need_a_fresh_keyframe() {
    let queue = Outgoing::default();
    queue.available(true);
    assert!(queue.send(frame(1, true)));
    queue.available(false);
    queue.available(true);
    assert!(!queue.send(frame(2, false)));
    assert!(queue.send(frame(3, true)));
    assert_eq!(queue.next().await, Some(frame(3, true)));
    assert!(queue.send(frame(4, false)));
    queue.restart();
    assert!(!queue.send(frame(5, false)));
    assert!(queue.send(frame(6, true)));
    assert_eq!(queue.next().await, Some(frame(6, true)));
    let mut resized = frame(7, false);
    resized.width *= 2;
    assert!(!queue.send(resized));
    let mut malformed = frame(8, false);
    malformed.keyframe = true;
    assert!(!queue.send(malformed));
    let mut invalid_rate = frame(9, true);
    invalid_rate.fps = 0;
    assert!(!queue.send(invalid_rate));
}
