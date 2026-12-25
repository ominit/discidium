use super::*;

#[test]
fn the_waveform_has_one_level_for_each_tenth_of_a_second() {
    let mut recorder = Recorder::new().unwrap();
    let mut shown = Vec::new();
    for index in 0..105 {
        let loudness = if index < 50 { 0.0 } else { 0.5 };
        shown.extend(recorder.add(&[loudness; BLOCK]));
    }
    assert_eq!(shown.len(), 10);
    let recording = recorder.finish();
    assert_eq!(recording.waveform.len(), 11);
    assert_eq!(recording.waveform.first(), Some(&0));
    assert!(recording.waveform.last().is_some_and(|level| *level > 200));
    assert!((recording.seconds - 1.05).abs() < 1e-9);
}

#[test]
fn long_waveforms_keep_their_peaks() {
    let mut levels = vec![10; 1_000];
    levels[500] = 200;
    let short = shorten(&levels);
    assert_eq!(short.len(), MOST_LEVELS);
    assert_eq!(short.iter().filter(|level| **level == 200).count(), 1);
}
