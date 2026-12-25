use std::time::{Duration, Instant};

use super::*;
use crate::track::tests::wav;

fn source(from: f64, speed: u16) -> Playback {
    Playback {
        bytes: wav(48_000, 1, 2.0, 440.0),
        name: "tone.wav".to_owned(),
        from,
        speed,
    }
}

fn listen(player: &Player, mut done: impl FnMut(&Progress) -> bool) -> (usize, Vec<Progress>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let (mut blocks, mut heard) = (0, Vec::new());
    while Instant::now() < deadline {
        let mut mixed = [0.0; BLOCK * 2];
        let before = heard.len();
        player.mix(&mut mixed, 1.0, |progress| heard.push(progress));
        let news = heard.get(before..).unwrap_or_default();
        blocks += news
            .iter()
            .filter(|news| matches!(news, Progress::At(_)))
            .count();
        if news.iter().any(&mut done) {
            return (blocks, heard);
        }
        if news.is_empty() {
            thread::sleep(Duration::from_millis(1));
        }
    }
    panic!("never got there: {heard:?}");
}

fn is_end(progress: &Progress) -> bool {
    *progress == Progress::End
}

#[test]
fn plays_to_the_end_and_again_from_a_chosen_moment() {
    let player = Player::start(source(0.0, 100)).unwrap();
    let (blocks, heard) = listen(&player, is_end);
    assert_eq!(blocks, 200);
    assert!(matches!(heard[0], Progress::Length(Some(length)) if (length - 2.0).abs() < 0.01));
    player.seek(1.5);
    let (blocks, heard) = listen(&player, is_end);
    assert!((49..=51).contains(&blocks), "{blocks}");
    assert!(
        matches!(heard[0], Progress::At(at) if (at - 1.5).abs() < 0.03),
        "{:?}",
        heard[0]
    );
}

#[test]
fn a_seek_drops_what_was_already_decoded() {
    let player = Player::start(source(0.0, 100)).unwrap();
    listen(&player, |progress| matches!(progress, Progress::At(_)));
    thread::sleep(Duration::from_millis(50));
    player.seek(0.5);
    player.seek(1.0);
    let (_, heard) = listen(&player, |progress| matches!(progress, Progress::At(_)));
    assert!(
        matches!(heard[0], Progress::At(at) if (at - 1.0).abs() < 0.03),
        "{heard:?}"
    );
}

#[test]
fn double_speed_takes_half_the_time() {
    let player = Player::start(source(0.0, 200)).unwrap();
    let (blocks, heard) = listen(&player, is_end);
    assert!((95..=110).contains(&blocks), "{blocks}");
    let last = heard.iter().rev().find_map(|progress| match progress {
        Progress::At(at) => Some(*at),
        Progress::Length(_) | Progress::End | Progress::Failed(_) => None,
    });
    assert!(last.unwrap() > 1.9, "{last:?}");
}

#[test]
fn a_broken_file_says_so() {
    let broken = Playback {
        bytes: b"not audio".to_vec().into(),
        ..source(0.0, 100)
    };
    let player = Player::start(broken).unwrap();
    listen(&player, |progress| matches!(progress, Progress::Failed(_)));
}
