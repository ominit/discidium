use std::time::Duration;

use super::*;

#[test]
fn falls_back_to_input_in_the_app() {
    let started = Instant::now();
    let now = started + Duration::from_secs(100);
    let app = Activity::default();
    assert_eq!(app.last_activity(None, started, now), started);
    let typed = started + Duration::from_secs(40);
    assert_eq!(app.last_activity(Some(typed), started, now), typed);
}

#[test]
fn trusts_the_system_when_it_reports_idle() {
    let started = Instant::now();
    let now = started + Duration::from_secs(100);
    let idle_since = Arc::new(Mutex::new(None));
    let system = Activity {
        system: Some(Arc::clone(&idle_since)),
    };
    assert_eq!(system.last_activity(None, started, now), now);
    let went_idle = started + Duration::from_secs(20);
    *idle_since.lock().unwrap() = Some(went_idle);
    assert_eq!(system.last_activity(Some(now), started, now), went_idle);
}
