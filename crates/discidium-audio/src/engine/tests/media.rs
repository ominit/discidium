use super::*;
use crate::StreamEncoder;
use crate::track::tests::wav;

#[test]
fn only_the_file_reaches_the_stream_while_a_call_and_another_stream_are_playing() {
    let mut worker = Worker::new(Settings::default(), Box::new(|_| {})).unwrap();
    let (commands, received) = channel();
    let mut feed = Engine { commands }.share_media();
    worker.obey(received.recv().unwrap());
    let mut bytes = wav(RATE, 2, 1.0, 440.0);
    for stereo in Arc::make_mut(&mut bytes)[44..].as_chunks_mut::<8>().0 {
        stereo[4..].fill(0);
    }
    worker.obey(Command::Play(Playback {
        bytes,
        name: "left.wav".into(),
        from: 0.0,
        speed: 100,
    }));
    let packets = tone();
    let deadline = Instant::now() + Duration::from_secs(5);
    for (sequence, packet) in (0..).zip(packets.iter().cycle()) {
        assert!(Instant::now() < deadline, "no file audio arrived");
        for source in [Source::Voice(GRACE), Source::Stream(GRACE)] {
            worker.hear(
                source,
                Heard {
                    user: GRACE,
                    sequence,
                    time: 0,
                    level: None,
                    opus: packet.clone(),
                },
            );
        }
        if sequence < 3 {
            continue;
        }
        let first = worker.mix();
        let second = worker.mix();
        let mut shared = [0.0; StreamEncoder::SAMPLES];
        if feed.mix(&mut shared) {
            assert!(worker.speakers.values().all(|(_, talking)| *talking));
            assert!(
                first
                    .iter()
                    .chain(&second)
                    .skip(1)
                    .step_by(2)
                    .any(|v| v.abs() > 0.01)
            );
            assert!(shared.as_chunks::<2>().0.iter().any(|[l, _]| l.abs() > 0.1));
            assert!(
                shared
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .all(|[_, r]| r.abs() < 0.0001)
            );
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    worker.obey(Command::StopPlaying);
    worker.obey(Command::Chime(Chime::Joined));
    worker.obey(Command::Ring(Some(Ring::Incoming)));
    worker.mix();
    worker.mix();
    assert!(!feed.mix(&mut [0.0; StreamEncoder::SAMPLES]));
    drop(feed);
    worker.mix();
    assert!(worker.share.is_none());
}
