use opus::{Application, Encoder};

use super::*;

struct Talker {
    encoder: Encoder,
    sequence: u64,
    at: usize,
}

impl Talker {
    fn new() -> Self {
        Self {
            encoder: Encoder::new(RATE, Channels::Mono, Application::Voip).unwrap(),
            sequence: 100,
            at: 0,
        }
    }

    fn next(&mut self) -> (u64, Vec<u8>) {
        let samples: Vec<f32> = (self.at..self.at + USUAL_FRAME)
            .map(|index| (index as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.5)
            .collect();
        self.at += USUAL_FRAME;
        self.sequence += 1;
        let opus = self.encoder.encode_vec_float(&samples, 1_275).unwrap();
        (self.sequence, opus)
    }

    fn silence(&mut self) -> (u64, Vec<u8>) {
        self.sequence += 1;
        (self.sequence, SILENCE.to_vec())
    }
}

fn loudness(block: Option<Stereo>) -> f32 {
    block.map_or(0.0, |block| {
        block
            .iter()
            .fold(0.0, |peak: f32, sample| peak.max(sample.abs()))
    })
}

fn drain(speaker: &mut Speaker, blocks: usize) -> Vec<f32> {
    (0..blocks).map(|_| loudness(speaker.pull())).collect()
}

#[test]
fn plays_what_was_said() {
    let (mut talker, mut speaker) = (Talker::new(), Speaker::new().unwrap());
    let mut heard = Vec::new();
    for _ in 0..50 {
        let (sequence, opus) = talker.next();
        speaker.push(sequence, opus);
        heard.extend(drain(&mut speaker, 2));
    }
    assert!(speaker.is_talking());
    assert!(heard[10..].iter().all(|peak| *peak > 0.3), "{heard:?}");
    for _ in 0..5 {
        let (sequence, opus) = talker.silence();
        speaker.push(sequence, opus);
    }
    let after = drain(&mut speaker, 30);
    assert!(!speaker.is_talking());
    assert!(after[20..].iter().all(|peak| *peak < 0.01), "{after:?}");
}

#[test]
fn puts_shuffled_packets_back_in_order_and_hides_a_lost_one() {
    let (mut talker, mut speaker) = (Talker::new(), Speaker::new().unwrap());
    let mut packets: Vec<_> = (0..40).map(|_| talker.next()).collect();
    for pair in packets.as_chunks_mut::<2>().0 {
        pair.swap(0, 1);
    }
    packets.remove(21);
    let mut heard = Vec::new();
    for pair in packets.chunks(2) {
        for (sequence, opus) in pair {
            speaker.push(*sequence, opus.clone());
        }
        heard.extend(drain(&mut speaker, 4));
    }
    assert!(heard[8..76].iter().all(|peak| *peak > 0.2), "{heard:?}");
}

#[test]
fn a_shaky_connection_gets_a_longer_buffer() {
    let (mut talker, mut speaker) = (Talker::new(), Speaker::new().unwrap());
    let mut hidden = Vec::new();
    for _ in 0..40 {
        let mut concealed = 0;
        for blocks in [14, 2] {
            for _ in 0..4 {
                let (sequence, opus) = talker.next();
                speaker.push(sequence, opus);
            }
            for _ in 0..blocks {
                speaker.pull();
                concealed = concealed.max(speaker.concealed);
            }
        }
        hidden.push(concealed);
    }
    assert!(speaker.delay > SHORTEST_DELAY, "{}", speaker.delay);
    assert!(hidden[0] > 0);
    assert_eq!(hidden[30..].iter().sum::<usize>(), 0, "{hidden:?}");
}

#[test]
fn a_backlog_does_not_add_lasting_delay() {
    let (mut talker, mut speaker) = (Talker::new(), Speaker::new().unwrap());
    for _ in 0..18 {
        let (sequence, opus) = talker.next();
        speaker.push(sequence, opus);
    }
    for _ in 0..1_000 {
        let (sequence, opus) = talker.next();
        speaker.push(sequence, opus);
        drain(&mut speaker, 2);
    }
    assert!(speaker.waiting.len() <= speaker.delay + 1);
}

#[test]
fn a_stalled_output_keeps_only_the_newest_packets() {
    let mut speaker = Speaker::new().unwrap();
    for sequence in 0..1_000 {
        speaker.push(sequence, SILENCE.to_vec());
        assert!(speaker.waiting.len() <= MAX_BACKLOG);
    }
    speaker.push(1, SILENCE.to_vec());
    let oldest = 1_000 - MAX_BACKLOG as u64;
    assert!(speaker.waiting.keys().copied().eq(oldest..1_000));
    assert!(speaker.pull().is_some());
    assert_eq!(speaker.next, Some(oldest + 1));

    for sequence in 1_000..2_000 {
        speaker.push(sequence, SILENCE.to_vec());
    }
    assert!(speaker.pull().is_some());
    assert_eq!(speaker.next, Some(2_000 - MAX_BACKLOG as u64 + 1));
}

#[test]
fn rejects_late_packets_but_allows_a_new_sequence_after_idle() {
    let mut speaker = Speaker::new().unwrap();
    speaker.push(500, SILENCE.to_vec());
    speaker.push(501, SILENCE.to_vec());
    drain(&mut speaker, 5);
    speaker.push(500, SILENCE.to_vec());
    assert!(speaker.waiting.is_empty());

    drain(&mut speaker, IDLE_LIMIT);
    let mut talker = Talker::new();
    for _ in 0..4 {
        let (sequence, opus) = talker.next();
        speaker.push(sequence, opus);
    }
    let heard = drain(&mut speaker, 6);
    assert!(speaker.is_talking());
    assert!(heard.iter().any(|peak| *peak > 0.3));
}

#[test]
fn damaged_audio_is_not_fatal() {
    let mut speaker = Speaker::new().unwrap();
    for sequence in 0..20 {
        speaker.push(sequence, vec![0xFF; 7]);
        drain(&mut speaker, 2);
    }
}
