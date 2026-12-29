use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::http::StatusCode;

use super::*;
use crate::images::AVATAR_PT;
use crate::state::{Inbox, Wake};

const URL: &str = "https://cdn.example.com/wave.webp";
const PATIENCE: Duration = Duration::from_secs(30);

struct Desk {
    images: Images,
    woken: Receiver<()>,
    asked: Arc<AtomicUsize>,
    start: Instant,
    _runtime: tokio::runtime::Runtime,
}

impl Desk {
    fn answering(answers: Vec<(u16, Option<&'static str>)>) -> Self {
        Self::serving(answers, "picture")
    }

    fn serving(answers: Vec<(u16, Option<&'static str>)>, body: &'static str) -> Self {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        let answer = move || async move {
            let (status, wait) = answers
                .get(count.fetch_add(1, Ordering::SeqCst))
                .copied()
                .unwrap_or((200, None));
            let headers = wait.map(|wait| [("retry-after", wait)]);
            (StatusCode::from_u16(status).unwrap(), headers, body)
        };
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let address = listener.local_addr().unwrap();
        runtime.spawn(async move {
            axum::serve(listener, Router::new().fallback(answer))
                .await
                .unwrap();
        });
        let (waker, woken) = channel();
        let wake: Wake = Arc::new(move || {
            let _ = waker.send(());
        });
        let images = Images::new(
            runtime.handle().clone(),
            wake,
            Some(Transport::bot().unwrap()),
            Some(format!("http://{address}")),
        );
        Self {
            images,
            woken,
            asked,
            start: Instant::now(),
            _runtime: runtime,
        }
    }

    fn failing(times: usize) -> Self {
        Self::answering(vec![(503, None); times])
    }

    fn ask(&mut self) {
        self.images.request(URL, AVATAR_PT);
        self.woken.recv_timeout(PATIENCE).unwrap();
    }

    fn wait_for_image(&mut self) {
        let deadline = Instant::now() + PATIENCE;
        while !self.images.is_loaded(URL) {
            self.woken
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            self.images.artwork_ready();
        }
        self.images.get(URL).unwrap().wait().unwrap();
        self.images.finish_cache();
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn release(&mut self, seconds: u64) -> bool {
        self.images
            .release_failed(self.start + Duration::from_secs(seconds))
    }

    fn next(&mut self, seconds: u64) -> Option<u64> {
        self.images
            .next_release(self.start + Duration::from_secs(seconds))
            .map(|wait| wait.as_secs())
    }
}

#[test]
fn a_failed_picture_can_be_asked_for_again_after_a_wait() {
    let mut desk = Desk::failing(1);
    desk.ask();
    assert!(!desk.release(0));
    assert_eq!(desk.next(0), Some(2));
    desk.images.request(URL, AVATAR_PT);
    assert!(desk.images.is_expected(URL));
    assert!(!desk.release(1));
    assert_eq!(desk.asked(), 1);

    assert!(desk.release(2));
    assert!(!desk.images.is_expected(URL));
    assert_eq!(desk.next(2), None);
    desk.ask();
    let Ok(Inbox::Avatar { url, bytes }) =
        desk.images.replies.try_recv().map(|reply| reply.message)
    else {
        panic!("the picture never arrived");
    };
    assert_eq!((url.as_str(), bytes.as_slice()), (URL, &b"picture"[..]));
    desk.images.loaded(url, bytes);
    assert!(!desk.release(1000));
    assert!(desk.images.retries.failed.is_empty());
    assert_eq!(desk.asked(), 2);
}

#[test]
fn a_picture_nobody_wants_is_not_fetched_again() {
    let mut desk = Desk::failing(1);
    desk.ask();
    desk.release(0);
    assert!(desk.release(2));
    assert!(!desk.release(1000));
    assert_eq!(desk.next(1000), None);
    assert_eq!(desk.asked(), 1);
}

#[test]
fn retries_slow_down_and_stop_until_the_next_connection() {
    let mut desk = Desk::failing(5);
    for (failed, due) in [(0, 2), (2, 10), (10, 42)] {
        desk.ask();
        assert!(!desk.release(failed));
        assert_eq!(desk.next(failed), Some(due - failed));
        assert!(!desk.release(due - 1));
        assert!(desk.release(due));
    }
    desk.ask();
    assert!(!desk.release(42));
    assert!(!desk.release(10_000));
    assert_eq!(desk.next(10_000), None);
    assert!(desk.images.is_expected(URL));

    desk.images.reconnected();
    assert!(desk.release(10_000));
    desk.ask();
    assert!(!desk.release(10_000));
    assert_eq!(desk.next(10_000), Some(2));
    assert_eq!(desk.asked(), 5);
}

#[test]
fn a_rate_limit_is_waited_out_even_after_reconnecting() {
    let mut desk = Desk::answering(vec![(429, Some("600"))]);
    desk.ask();
    assert!(!desk.release(0));
    assert_eq!(desk.next(0), Some(600));
    desk.images.reconnected();
    assert!(!desk.release(599));
    assert!(desk.release(600));
}

#[test]
fn an_endless_wait_does_not_overflow() {
    let mut desk = Desk::answering(vec![(429, Some("18446744073709551615"))]);
    desk.ask();
    assert!(!desk.release(0));
    assert_eq!(desk.next(0), None);
    assert!(desk.images.is_expected(URL));
}

#[test]
fn a_missing_picture_is_never_asked_for_again() {
    let mut desk = Desk::answering(vec![(404, None)]);
    desk.ask();
    assert!(!desk.release(0));
    desk.images.reconnected();
    assert!(!desk.release(10_000));
    assert_eq!(desk.next(10_000), None);
    assert!(desk.images.is_expected(URL));
}

#[test]
fn failed_artwork_falls_back_at_once_without_a_retry() {
    let mut desk = Desk::failing(1);
    desk.images.request_art(URL);
    desk.woken.recv_timeout(PATIENCE).unwrap();
    let Ok(Inbox::Artwork { url, bytes: None }) =
        desk.images.replies.try_recv().map(|reply| reply.message)
    else {
        panic!("the artwork did not fail");
    };
    desk.images.artwork_loaded(url, None);
    assert!(desk.images.artwork_failed(URL));
    assert!(!desk.release(10_000));
    assert_eq!(desk.asked(), 1);
}

#[tokio::test]
async fn a_stalled_image_download_can_be_retried() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/picture", listener.local_addr().unwrap());
    let transport = Transport::bot().unwrap();
    let failure = tokio::time::timeout(
        PATIENCE,
        download(&transport, &url, Duration::from_millis(50)),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(failure.temporary);
}

const SVG: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'/>";

#[test]
fn downloaded_art_is_available_offline_and_corruption_is_repaired() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("images");
    let mut desk = Desk::serving(vec![], SVG);
    desk.images.set_cache(Some(folder.clone()));
    desk.images.request_art(URL);
    desk.wait_for_image();
    assert_eq!(desk.asked(), 1);
    let path = std::fs::read_dir(&folder)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();

    desk.images.set_cache(None);
    desk.images.set_online(false);
    desk.images.set_cache(Some(folder.clone()));
    desk.images.request(URL, AVATAR_PT);
    desk.wait_for_image();
    assert_eq!(desk.asked(), 1);

    desk.images.set_cache(None);
    std::fs::write(&path, b"broken").unwrap();
    desk.images.set_cache(Some(folder.clone()));
    desk.images.request(URL, AVATAR_PT);
    desk.images.finish_cache();
    assert_eq!(desk.asked(), 1);
    desk.images.set_online(true);
    desk.wait_for_image();
    assert_eq!(desk.asked(), 2);

    desk.images.set_cache(None);
    desk.images.fetch.transport = None;
    desk.images.set_cache(Some(folder));
    desk.images.request(URL, AVATAR_PT);
    desk.wait_for_image();
}

#[test]
fn going_online_during_a_disk_miss_never_loses_or_duplicates_the_request() {
    let dir = tempfile::tempdir().unwrap();
    let mut desk = Desk::serving(vec![], SVG);
    desk.images.set_cache(Some(dir.path().join("images")));
    desk.images.set_online(false);
    desk.images.request(URL, AVATAR_PT);
    desk.images.set_online(true);
    desk.images.request(URL, AVATAR_PT);
    desk.wait_for_image();
    assert_eq!(desk.asked(), 1);
}

#[test]
fn switching_accounts_drops_queued_replies_and_forgetting_orders_after_writes() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("one");
    let second = dir.path().join("two");
    let mut desk = Desk::serving(vec![], SVG);
    desk.images.set_cache(Some(first.clone()));
    let old = desk.images.fetch.inbox.clone();
    desk.ask();
    desk.images.set_cache(Some(second.clone()));
    assert!(old.is_closed());
    assert!(!desk.images.artwork_ready());
    assert!(!desk.images.is_expected(URL));
    desk.images.finish_cache();
    assert!(!first.exists());
    assert!(!second.exists());

    desk.ask();
    assert!(desk.images.artwork_ready());
    assert!(desk.images.is_loaded(URL));
    desk.images.forget_cache(&second);
    desk.images.finish_cache();
    assert!(!desk.images.is_loaded(URL));
    assert!(!second.exists());
}

#[test]
fn unsuccessful_responses_and_undecodable_bodies_never_reach_disk() {
    let dir = tempfile::tempdir().unwrap();
    let mut desk = Desk::failing(1);
    desk.images.set_cache(Some(dir.path().to_owned()));
    desk.ask();
    desk.release(0);
    assert!(desk.release(2));
    desk.ask();
    assert!(desk.images.artwork_ready());
    desk.images.finish_cache();
    assert_eq!(desk.asked(), 2);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
