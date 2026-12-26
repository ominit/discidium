use super::sounds::{ending, fan, together, voice};
use super::*;

fn chosen(noise_suppression: bool, echo_cancellation: bool, automatic_gain: bool) -> Settings {
    Settings {
        noise_suppression,
        echo_cancellation,
        automatic_gain,
        ..Settings::default()
    }
}

fn worker(settings: Settings) -> Worker {
    Worker::new(settings, Box::new(|_| {})).unwrap()
}

fn cleaned(worker: &mut Worker, sound: &[f32]) -> Vec<f32> {
    let blocks = sound.as_chunks::<BLOCK>().0;
    blocks
        .iter()
        .flat_map(|block| worker.clean(block))
        .collect()
}

fn after_switching(from: Settings, to: Settings, sound: &[f32]) -> f32 {
    let mut worker = worker(from);
    cleaned(&mut worker, &sound[..sound.len() / 3]);
    worker.obey(Command::Set(Box::new(to)));
    decibels(ending(&cleaned(&mut worker, &sound[sound.len() / 3..])))
}

fn noise_suppression_is_clear(echo_cancellation: bool, automatic_gain: bool) {
    let on = chosen(true, echo_cancellation, automatic_gain);
    let off = chosen(false, echo_cancellation, automatic_gain);
    for level in [-55.0, -40.0] {
        let sound = fan(12, level);
        for from in [&on, &off] {
            let quiet = after_switching(from.clone(), on.clone(), &sound);
            let loud = after_switching(from.clone(), off.clone(), &sound);
            assert!(loud - quiet > 13.0, "{from:?}: {quiet} on, {loud} off");
        }
    }
}

#[test]
fn noise_suppression_is_clear_with_everything_on() {
    noise_suppression_is_clear(true, true);
}

#[test]
fn noise_suppression_is_clear_with_automatic_gain() {
    noise_suppression_is_clear(false, true);
}

#[test]
fn noise_suppression_is_clear_alone() {
    noise_suppression_is_clear(false, false);
}

#[test]
fn noise_suppression_leaves_the_voice_alone() {
    let sound = together(&voice(8, -25.0), &fan(8, -45.0));
    let level = |suppressed| {
        let settings = chosen(suppressed, true, true);
        decibels(ending(&cleaned(&mut worker(settings), &sound)))
    };
    let (on, off) = (level(true), level(false));
    assert!((on - off).abs() < 3.0, "{on} on, {off} off");
}

#[test]
fn automatic_gain_can_be_switched() {
    let sound = voice(10, -45.0);
    let (on, off) = (chosen(true, true, true), chosen(true, true, false));
    let louder = after_switching(off.clone(), on.clone(), &sound);
    let same = after_switching(on, off, &sound);
    assert!(louder - same > 8.0, "{louder} on, {same} off");
}

#[test]
fn echo_cancellation_can_be_switched() {
    let far = voice(8, -22.0);
    let echo = |from: bool, to: bool| {
        let mut worker = worker(chosen(false, from, false));
        let mut left = Vec::new();
        let mut air = vec![0.0; BLOCK * 4];
        air.extend(far.iter().map(|sample| sample * 0.2));
        let blocks = far.as_chunks::<BLOCK>().0.iter();
        for (index, (far, heard)) in blocks.zip(air.as_chunks::<BLOCK>().0).enumerate() {
            if index == 200 {
                worker.obey(Command::Set(Box::new(chosen(false, to, false))));
            }
            let mut unused = [0.0; BLOCK];
            let render = worker
                .processing
                .process_render_f32(&[far], &mut [&mut unused]);
            assert!(render.is_ok());
            left.extend(worker.clean(heard));
        }
        decibels(ending(&left))
    };
    let (on, off) = (echo(false, true), echo(true, false));
    assert!(off - on > 20.0, "{on} on, {off} off");
}
