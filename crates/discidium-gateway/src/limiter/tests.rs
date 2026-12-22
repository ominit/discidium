use super::*;

#[test]
fn delays_once_the_window_is_full() {
    let start = Instant::now();
    let mut limiter = Limiter::new(2, Duration::from_secs(10));
    assert_eq!(limiter.delay(start), None);
    limiter.record(start);
    limiter.record(start + Duration::from_secs(1));
    assert_eq!(
        limiter.delay(start + Duration::from_secs(4)),
        Some(Duration::from_secs(6))
    );
    assert_eq!(limiter.delay(start + Duration::from_secs(10)), None);
}
