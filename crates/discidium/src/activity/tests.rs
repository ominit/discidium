use super::*;

impl Activity {
    pub(crate) fn sampled(at: Instant, quiet: Duration) -> Self {
        let (request, _) = mpsc::sync_channel(1);
        let sample = Sample {
            measured: Some(at),
            quiet,
            pending: false,
        };
        Self {
            source: OnceLock::from(Source::Polled {
                request,
                sample: Arc::new(Mutex::new(sample)),
            }),
            wake: None,
        }
    }
}

#[test]
fn only_a_recent_system_reading_can_report_idle() {
    let at = Instant::now();
    let idle = Duration::from_mins(12);
    let activity = Activity::sampled(at, idle);
    assert_eq!(activity.idle_for(at), idle);
    assert_eq!(
        activity.idle_for(at + Duration::from_mins(1)),
        Duration::ZERO
    );
    assert_eq!(
        Activity::default().idle_for(at + Duration::from_mins(20)),
        Duration::ZERO
    );
}

#[test]
fn an_old_sample_never_ticks_over_the_idle_threshold_by_itself() {
    let at = Instant::now();
    let quiet = Duration::from_secs(59);
    let activity = Activity::sampled(at, quiet);
    assert_eq!(activity.idle_for(at + Duration::from_secs(3)), quiet);
}

#[test]
fn polling_wakes_the_app_on_idle_and_resume_and_clears_failed_readings() {
    let (send, values) = mpsc::channel();
    let (wake, woke) = mpsc::channel();
    let source = Source::poll(
        move || values.recv().unwrap(),
        Arc::new(move || wake.send(()).unwrap()),
    );
    let activity = Activity {
        source: OnceLock::from(source),
        wake: None,
    };
    let idle = Duration::from_mins(11);
    let recent = Duration::from_secs(1);
    for reading in [Some(idle), Some(recent), Some(idle), None] {
        send.send(reading).unwrap();
        activity.idle_for(Instant::now() + Duration::from_secs(2));
        woke.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            activity.idle_for(Instant::now()),
            reading.unwrap_or_default()
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_counts_time_between_idle_and_resume_notifications() {
    let since = Arc::new(Mutex::new(None));
    let activity = Activity {
        source: OnceLock::from(Source::Wayland(Arc::clone(&since))),
        wake: None,
    };
    let at = Instant::now();
    let now = at + Duration::from_mins(11);
    assert_eq!(activity.idle_for(now), Duration::ZERO);
    *since.lock().unwrap() = Some(at);
    assert_eq!(activity.idle_for(now), Duration::from_mins(11));
    *since.lock().unwrap() = None;
    assert_eq!(activity.idle_for(now), Duration::ZERO);
}
