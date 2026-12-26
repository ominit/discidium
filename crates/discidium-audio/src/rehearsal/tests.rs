use super::*;
use sonora::Config;

fn rehearsal() -> Rehearsal {
    Rehearsal::new(AudioProcessing::builder().config(Config::default()).build())
}

fn play(rehearsal: &mut Rehearsal) -> f32 {
    let mut mixed = [0.0; BLOCK * 2];
    rehearsal.mix(&mut mixed, 1.0);
    mixed[0]
}

#[test]
fn a_burst_from_the_microphone_does_not_add_lasting_delay() {
    let mut rehearsal = rehearsal();
    for _ in 0..100 {
        rehearsal.add(&[0.1; BLOCK], &[0.1; BLOCK], None);
    }
    assert!(rehearsal.waiting.len() <= LONGEST_DELAY);
}

#[test]
fn running_dry_waits_until_there_is_enough_again() {
    let mut rehearsal = rehearsal();
    let block = [0.1; BLOCK];
    let mut heard = Vec::new();
    for _ in 0..4 {
        rehearsal.add(&block, &block, None);
        heard.push(play(&mut rehearsal) > 0.0);
    }
    assert_eq!(heard, [false, false, false, true]);
    while !rehearsal.waiting.is_empty() {
        assert!(play(&mut rehearsal) > 0.0);
    }
    play(&mut rehearsal);
    rehearsal.add(&block, &block, None);
    assert!(play(&mut rehearsal).abs() < f32::EPSILON);
}
