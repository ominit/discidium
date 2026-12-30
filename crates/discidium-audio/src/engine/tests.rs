use std::sync::{Arc, Mutex};

use discidium_voice::SILENCE;

use super::*;

mod media;
mod microphone_test;
mod processing;
mod push_to_talk;
mod sounds;

const GRACE: UserId = UserId::new(2);

fn tone() -> Vec<Vec<u8>> {
    let mut encoder =
        opus::Encoder::new(RATE, opus::Channels::Mono, opus::Application::Audio).unwrap();
    let mut angle = 0.0_f32;
    (0..20)
        .map(|_| {
            let wave: Vec<f32> = (0..960)
                .map(|_| {
                    angle += 0.05;
                    0.3 * angle.sin()
                })
                .collect();
            encoder.encode_vec_float(&wave, 4_000).unwrap()
        })
        .collect()
}

fn loudness(settings: Settings, source: Source) -> (f32, usize) {
    let told = Arc::<Mutex<usize>>::default();
    let count = Arc::clone(&told);
    let mut worker = Worker::new(settings, Box::new(move |_| *count.lock().unwrap() += 1)).unwrap();
    for (sequence, opus) in tone().into_iter().chain([SILENCE.to_vec()]).enumerate() {
        worker.obey(Command::Hear(
            source,
            Heard {
                user: GRACE,
                sequence: sequence as u64,
                time: 0,
                level: None,
                opus,
            },
        ));
    }
    let mut loudest = 0.0_f32;
    for _ in 0..30 {
        for sample in worker.mix() {
            loudest = loudest.max(sample.abs());
        }
    }
    let told = *told.lock().unwrap();
    (loudest, told)
}

#[test]
fn a_stream_has_its_own_volume_and_no_talking_ring() {
    let quiet_stream = Settings {
        stream_volumes: BTreeMap::from([(GRACE, 0.1)]),
        ..Settings::default()
    };
    let (voice, voice_told) = loudness(quiet_stream.clone(), Source::Voice(GRACE));
    let (stream, stream_told) = loudness(quiet_stream, Source::Stream(GRACE));
    assert!(voice > 0.2, "{voice}");
    assert!(stream > 0.0 && stream < voice / 5.0, "{stream}");
    assert!(voice_told > 0);
    assert_eq!(stream_told, 0);
    let deafened = Settings {
        deafened: true,
        ..Settings::default()
    };
    assert!(loudness(deafened, Source::Stream(GRACE)).0 < 0.001);
}

#[test]
fn replacing_or_closing_a_call_drops_its_speakers_but_not_streams() {
    let (notify, events) = channel();
    let mut worker = Worker::new(
        Settings::default(),
        Box::new(move |event| notify.send(event).unwrap()),
    )
    .unwrap();
    let (first, _old) = tokio::sync::mpsc::unbounded_channel();
    worker.obey(Command::Send(first.clone()));
    let voice = Source::Voice(GRACE);
    let stream = Source::Stream(GRACE);
    let packets = tone();
    let hear = |worker: &mut Worker, source, start: u64| {
        for (offset, opus) in packets.iter().take(4).enumerate() {
            worker.obey(Command::Hear(
                source,
                Heard {
                    user: GRACE,
                    sequence: start + offset as u64,
                    time: 0,
                    level: None,
                    opus: opus.clone(),
                },
            ));
        }
    };
    let talking = |on| AudioEvent::Talking {
        user: Some(GRACE),
        on,
    };
    hear(&mut worker, voice, 500);
    hear(&mut worker, stream, 500);
    worker.mix();
    assert_eq!(events.try_recv().unwrap(), talking(true));
    worker.obey(Command::Send(first));
    assert!(worker.speakers.contains_key(&voice));

    let (second, receiver) = tokio::sync::mpsc::unbounded_channel();
    worker.obey(Command::Send(second));
    assert_eq!(events.try_recv().unwrap(), talking(false));
    assert!(!worker.speakers.contains_key(&voice));
    assert!(worker.speakers[&stream].0.is_talking());
    hear(&mut worker, voice, 1);
    worker.mix();
    assert_eq!(events.try_recv().unwrap(), talking(true));

    drop(receiver);
    worker.play();
    assert_eq!(events.try_recv().unwrap(), talking(false));
    assert!(!worker.speakers.contains_key(&voice));
    assert!(worker.speakers[&stream].0.is_talking());
    assert!(worker.frames.is_none());
}

#[test]
fn device_recovery_is_reported_once_and_only_after_a_successful_open() {
    let mut port = Port::new();
    let check = |port: &mut Port<()>, result| {
        port.check(
            |_| false,
            || result,
            AudioEvent::InputFailed,
            AudioEvent::InputRecovered,
        )
    };
    let missing = || Err(Error::Missing("microphone"));
    assert_eq!(
        check(&mut port, missing()),
        Some(AudioEvent::InputFailed("no microphone found".to_owned()))
    );
    assert_eq!(check(&mut port, Ok(())), None);
    assert!(port.device.is_none());
    port.retry = Instant::now();
    assert_eq!(check(&mut port, missing()), None);
    port.close();
    assert_eq!(check(&mut port, Ok(())), Some(AudioEvent::InputRecovered));
    assert_eq!(check(&mut port, Ok(())), None);
    port.close();
    assert_eq!(check(&mut port, Ok(())), None);
}
