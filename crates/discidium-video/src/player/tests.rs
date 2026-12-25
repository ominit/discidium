use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use discidium_model::UserId;
use discidium_replay::{Card, CardEncoder};
use discidium_voice::{Codec, Turn};

use super::*;

const WAIT: Duration = Duration::from_secs(10);

struct Cinema {
    player: Player,
    encoder: CardEncoder,
    shown: Receiver<u16>,
    gate: Sender<()>,
    stuck: Arc<AtomicUsize>,
}

fn cinema() -> Cinema {
    let (show, shown) = channel();
    let (gate, wait) = channel();
    let stuck = Arc::<AtomicUsize>::default();
    let complaints = Arc::clone(&stuck);
    let player = Player::start(
        move |picture| {
            let _ = show.send(Card::tick(&picture.planes[0], 64));
            let _ = wait.recv();
        },
        move || {
            complaints.fetch_add(1, Ordering::SeqCst);
        },
    )
    .unwrap();
    Cinema {
        player,
        encoder: CardEncoder::default(),
        shown,
        gate,
        stuck,
    }
}

impl Cinema {
    fn push(&mut self, tick: u16, keyframe: bool) {
        let (keyframe, data) = self.encoder.encode(Card::draw(4, 4, tick), keyframe);
        self.player.push(Encoded {
            user: UserId::new(1),
            codec: Codec::H264,
            turn: Turn::Upright,
            keyframe,
            data,
        });
    }

    fn next(&self) -> u16 {
        self.shown.recv_timeout(WAIT).unwrap()
    }

    fn let_through(&self) {
        self.gate.send(()).unwrap();
    }
}

#[test]
fn a_slow_screen_skips_to_the_newest_picture() {
    let mut cinema = cinema();
    cinema.push(1, true);
    assert_eq!(cinema.next(), 1);
    for tick in 2..=6 {
        cinema.push(tick, false);
    }
    cinema.push(7, true);
    cinema.let_through();
    assert_eq!(cinema.next(), 7);
    cinema.push(8, false);
    cinema.let_through();
    assert_eq!(cinema.next(), 8);
    assert_eq!(cinema.stuck.load(Ordering::SeqCst), 0);
}

#[test]
fn falling_too_far_behind_starts_over_at_a_keyframe() {
    let mut cinema = cinema();
    cinema.push(1, true);
    assert_eq!(cinema.next(), 1);
    for tick in 2..100 {
        cinema.push(tick, false);
        assert!(cinema.player.shared.lock().frames.len() <= MOST_WAITING);
    }
    assert_eq!(cinema.stuck.load(Ordering::SeqCst), 1);
    cinema.push(100, false);
    cinema.push(101, true);
    cinema.let_through();
    assert_eq!(cinema.next(), 101);
}

#[test]
fn a_damaged_frame_asks_for_a_keyframe() {
    let mut cinema = cinema();
    cinema.player.push(Encoded {
        user: UserId::new(1),
        codec: Codec::H264,
        turn: Turn::Upright,
        keyframe: true,
        data: vec![0, 0, 0, 1, 0x65, 0x88, 0x80, 0x10],
    });
    let deadline = Instant::now() + WAIT;
    while cinema.stuck.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
    cinema.push(5, true);
    assert_eq!(cinema.next(), 5);
}

#[test]
fn closing_the_player_ends_its_thread() {
    let cinema = cinema();
    let shared = Arc::downgrade(&cinema.player.shared);
    drop(cinema);
    let deadline = Instant::now() + WAIT;
    while shared.strong_count() > 0 {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
}
