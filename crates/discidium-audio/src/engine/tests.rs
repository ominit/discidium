use std::sync::{Arc, Mutex};

use discidium_voice::SILENCE;

use super::*;

mod microphone_test;
mod processing;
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
