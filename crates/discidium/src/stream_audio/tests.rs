use std::sync::mpsc::{RecvTimeoutError, channel, sync_channel};

use super::*;

const WAIT: Duration = Duration::from_secs(5);

#[test]
fn only_sends_complete_stereo_frames_and_stops_capture_on_drop() {
    let (sources, opened) = channel();
    let (frames, sent) = channel();
    let audio = StreamAudio::spawn(
        Arc::default(),
        Playback::Default,
        None,
        || Some(StreamStage::Live),
        move |config| {
            let (input, feeder) = AudioInputStream::open_synthetic(config)?;
            sources.send((input.clone(), feeder)).unwrap();
            Ok(input)
        },
        move |frame| frames.send(frame).unwrap(),
    )
    .unwrap();
    let (input, feeder) = opened.recv_timeout(WAIT).unwrap();
    assert_eq!(input.channels(), 2);
    assert_eq!(input.sample_rate(), SAMPLE_RATE);
    assert_eq!(input.capacity_samples(), 3 * StreamEncoder::SAMPLES);
    feeder.push_sine(440.0, 0.5, 800);
    feeder.push_sine(440.0, 0.5, 800);
    feeder.push_sine(440.0, 0.5, 320);
    let first = sent.recv_timeout(WAIT).unwrap();
    assert_eq!(first.time, 0);
    assert!(!first.opus.is_empty());
    assert_eq!(sent.recv_timeout(WAIT).unwrap().time, 960);
    assert!(audio.problem().is_none());
    drop(audio);
    assert_eq!(sent.recv_timeout(WAIT), Err(RecvTimeoutError::Disconnected));
    assert!(!input.is_running());
    assert_eq!(feeder.push_sine(440.0, 0.5, 960), 0);
}

#[test]
fn dropping_while_the_device_opens_revokes_buffered_audio() {
    let (sources, opened) = sync_channel(0);
    let (resume, ready) = sync_channel(0);
    let (frames, sent) = channel();
    let audio = StreamAudio::spawn(
        Arc::default(),
        Playback::Default,
        None,
        || Some(StreamStage::Live),
        move |config| {
            let (input, feeder) = AudioInputStream::open_synthetic(config)?;
            feeder.push_sine(220.0, 0.5, 960);
            sources.send(input.clone()).unwrap();
            ready.recv_timeout(WAIT).unwrap();
            Ok(input)
        },
        move |frame| frames.send(frame).unwrap(),
    )
    .unwrap();
    let input = opened.recv_timeout(WAIT).unwrap();
    drop(audio);
    resume.send(()).unwrap();
    assert_eq!(sent.recv_timeout(WAIT), Err(RecvTimeoutError::Disconnected));
    assert!(!input.is_running());
}

#[test]
fn a_lost_output_reports_why_without_sending_pending_audio() {
    let result = run(
        &Mutex::new(State::Running),
        &AtomicU32::default(),
        &Playback::Default,
        None,
        || Some(StreamStage::Live),
        |config| {
            let (input, feeder) = AudioInputStream::open_synthetic(config)?;
            feeder.push_sine(220.0, 0.5, 960);
            feeder.disconnect("output removed");
            Ok(input)
        },
        |_| panic!("sent buffered audio after disconnect"),
    );
    assert!(result.unwrap_err().contains("output removed"));
}

#[test]
fn an_ended_broadcast_discards_buffered_audio_without_waiting_for_ui_teardown() {
    let stage = std::cell::Cell::new(StreamStage::Live);
    let source = std::cell::OnceCell::new();
    run(
        &Mutex::new(State::Running),
        &AtomicU32::default(),
        &Playback::Default,
        None,
        || Some(stage.get()),
        |config| {
            let (input, feeder) = AudioInputStream::open_synthetic(config)?;
            feeder.push_sine(220.0, 0.5, 960);
            source.set(input.clone()).unwrap();
            stage.set(StreamStage::Ended);
            Ok(input)
        },
        |_| panic!("sent audio after broadcast ended"),
    )
    .unwrap();
    assert!(!source.get().unwrap().is_running());
}

#[test]
fn sharing_uses_the_chosen_output() {
    let playback = Playback::Device(AudioOutputDevice::new(
        "speakers",
        "Speakers",
        false,
        2,
        SAMPLE_RATE,
    ));
    let capture = Capture::open(&playback, None, |config| {
        AudioInputStream::open_synthetic(config).map(|(input, _)| input)
    })
    .unwrap();
    let endpoint = if cfg!(target_os = "linux") {
        "speakers.monitor"
    } else {
        "speakers"
    };
    let Input::Output(input) = &capture.input else {
        panic!("expected an output device")
    };
    assert_eq!(input.device_id().as_deref(), Some(endpoint));
}

#[test]
fn a_replacement_audio_source_continues_the_stream_clock() {
    let clock = Arc::<AtomicU32>::default();
    for expected in [0, 960] {
        let (frames, sent) = channel();
        let audio = StreamAudio::spawn(
            Arc::clone(&clock),
            Playback::Default,
            None,
            || Some(StreamStage::Live),
            |config| {
                let (input, feeder) = AudioInputStream::open_synthetic(config)?;
                feeder.push_sine(220.0, 0.5, 960);
                Ok(input)
            },
            move |frame| frames.send(frame).unwrap(),
        )
        .unwrap();
        assert_eq!(sent.recv_timeout(WAIT).unwrap().time, expected);
        drop(audio);
        assert_eq!(sent.recv_timeout(WAIT), Err(RecvTimeoutError::Disconnected));
    }
}
