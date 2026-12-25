use super::*;
use crate::recorder::Recorder;

pub fn wav(rate: u32, channels: u16, seconds: f32, pitch: f32) -> Arc<[u8]> {
    let frames = (0u32..)
        .map(|index| index as f32 / rate as f32)
        .take_while(|at| *at < seconds);
    let mut data = Vec::new();
    for at in frames {
        let sample = (at * pitch * std::f32::consts::TAU).sin() * 0.5;
        for _ in 0..channels {
            data.extend(sample.to_le_bytes());
        }
    }
    let size = u32::try_from(data.len()).unwrap();
    let frame = channels * 4;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend(3u16.to_le_bytes());
    file.extend(channels.to_le_bytes());
    file.extend(rate.to_le_bytes());
    file.extend((rate * u32::from(frame)).to_le_bytes());
    file.extend(frame.to_le_bytes());
    file.extend(32u16.to_le_bytes());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    file.extend(data);
    file.into()
}

fn rest(track: &mut Track) -> (f64, Vec<[f32; 2]>) {
    let first = track.next_sound().unwrap().unwrap();
    let mut frames = first.frames;
    while let Some(sound) = track.next_sound().unwrap() {
        frames.extend(sound.frames);
    }
    (first.at, frames)
}

pub fn crossings(frames: &[[f32; 2]]) -> usize {
    frames
        .windows(2)
        .filter(|pair| matches!(pair, [[a, _], [b, _]] if *a < 0.0 && *b >= 0.0))
        .count()
}

fn near(value: f64, wanted: f64, by: f64) {
    assert!((value - wanted).abs() <= by, "{value} is not near {wanted}");
}

#[test]
fn a_mono_file_at_another_rate_plays_at_ours() {
    let mut track = Track::open(wav(24_000, 1, 2.0, 440.0), "tone.wav").unwrap();
    near(track.length.unwrap(), 2.0, 0.01);
    let (start, frames) = rest(&mut track);
    near(start, 0.0, 0.0);
    near(frames.len() as f64, 96_000.0, 100.0);
    near(crossings(&frames) as f64, 880.0, 2.0);
    assert!(frames.iter().all(|[left, right]| left == right));
}

#[test]
fn seeking_starts_at_the_wanted_moment() {
    let mut track = Track::open(wav(48_000, 2, 3.0, 440.0), "tone.wav").unwrap();
    track.seek(2.0).unwrap();
    let (start, frames) = rest(&mut track);
    near(start, 2.0, 0.001);
    near(frames.len() as f64, 48_000.0, 60.0);
}

#[test]
fn a_recorded_voice_message_plays_back() {
    let mut recorder = Recorder::new().unwrap();
    for index in 0u16..300 {
        let block = std::array::from_fn(|at| {
            let at = f32::from(index).mul_add(480.0, at as f32) / 48_000.0;
            (at * 440.0 * std::f32::consts::TAU).sin() * 0.5
        });
        recorder.add(&block);
    }
    let recording = recorder.finish();
    near(recording.seconds, 3.0, 0.0);
    let ogg: Arc<[u8]> = recording.ogg.into();
    let mut track = Track::open(Arc::clone(&ogg), "voice-message.ogg").unwrap();
    near(track.length.unwrap(), 3.0, 0.02);
    let (_, frames) = rest(&mut track);
    near(frames.len() as f64, 144_000.0, 960.0);
    near(crossings(&frames) as f64, 1320.0, 15.0);

    track.seek(1.5).unwrap();
    let (start, frames) = rest(&mut track);
    near(start, 1.5, 0.001);
    near(frames.len() as f64, 72_000.0, 960.0);
    near(crossings(&frames) as f64, 660.0, 10.0);
}

#[test]
fn files_that_are_not_audio_are_refused() {
    let text: Arc<[u8]> = b"just some words, not a song".to_vec().into();
    assert!(Track::open(text, "song.mp3").is_err());
    let cut: Arc<[u8]> = wav(48_000, 1, 1.0, 440.0).get(..20).unwrap().into();
    assert!(Track::open(cut, "tone.wav").is_err());
}
