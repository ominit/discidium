use super::*;

#[test]
fn waits_only_when_the_bucket_is_empty() {
    let now = Instant::now();
    let mut bucket = Bucket::default();
    assert_eq!(bucket.wait_time(now), None);
    bucket.update(Some(1), Some(Duration::from_secs(2)), now);
    assert_eq!(bucket.wait_time(now), None);
    bucket.update(Some(0), Some(Duration::from_secs(2)), now);
    assert_eq!(bucket.wait_time(now), Some(Duration::from_secs(2)));
    assert_eq!(bucket.wait_time(now + Duration::from_secs(3)), None);
}

#[test]
fn global_blocks_keep_the_latest_deadline() {
    let now = Instant::now();
    let limiter = Limiter::default();
    limiter.block_globally(now + Duration::from_secs(5));
    limiter.block_globally(now + Duration::from_secs(1));
    assert_eq!(limiter.global_wait(now), Some(Duration::from_secs(5)));
}

#[test]
fn rejects_bad_durations() {
    assert_eq!(seconds(-1.0), None);
    assert_eq!(seconds(0.5), Some(Duration::from_millis(500)));
}
