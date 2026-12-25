use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rune_update::machine::Target;
use rune_update::platform::{Platform, Report, StageStep};
use rune_update::store::MemoryUpdateStore;

use super::*;
use crate::Release;

const NEXT: &str = "0.1.8";
const DOWNLOAD: &str = "https://example.com/discidium.AppImage";
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Fake {
    downloaded: Arc<AtomicBool>,
    broken: bool,
    left_behind: Option<Arc<AtomicBool>>,
    opened: Option<Arc<Mutex<Vec<String>>>>,
}

impl Platform for Fake {
    fn version(&self) -> &str {
        "0.1.7"
    }

    fn check(&self) -> Result<Option<Target>, String> {
        let version = NEXT.to_owned();
        Ok(Some(match self.opened {
            Some(_) => Target::External {
                version,
                url: DOWNLOAD.to_owned(),
            },
            None => Target::Restart(version),
        }))
    }

    fn stage(&self, report: Report<'_>) -> Result<(), String> {
        while !self.downloaded.load(Ordering::Acquire) {
            report(StageStep::Downloading { delta: false }, 43, 100);
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    fn install(&self) -> Result<(), String> {
        if self.broken {
            Err("the disk is full".to_owned())
        } else {
            Ok(())
        }
    }

    fn external(&self) -> bool {
        self.opened.is_some()
    }

    fn external_install(&self, url: &str) -> Result<(), String> {
        if let Some(opened) = &self.opened {
            opened.lock().unwrap().push(url.to_owned());
        }
        Ok(())
    }

    fn relaunches(&self) -> bool {
        true
    }

    fn supports_install_on_quit(&self) -> bool {
        true
    }

    fn installs_on_quit(&self) -> bool {
        self.left_behind.is_some()
    }

    fn install_on_quit(&self) {
        std::thread::sleep(Duration::from_millis(50));
        if let Some(installed) = &self.left_behind {
            installed.store(true, Ordering::Release);
        }
    }
}

fn updates(fake: Fake) -> Updates {
    let mut config = config(Path::new("unused"));
    config.initial_delay = Duration::ZERO;
    let news = Arc::new(News::default());
    let manifest = format!(
        r#"{{"release":{{"history":[{{"version":"{NEXT}","notes":"- Fix calls on Macs"}}]}}}}"#
    );
    news.publish(&manifest, "0.1.7");
    Updates::with_platform(
        &config,
        Box::new(move || Some(Arc::new(fake))),
        Arc::new(MemoryUpdateStore::default()),
        news,
        Arc::new(|| {}),
    )
}

fn news() -> Vec<Release> {
    vec![Release {
        version: NEXT.to_owned(),
        changes: vec!["Fix calls on Macs".to_owned()],
        ..Release::default()
    }]
}

fn until(updates: &mut Updates, done: impl Fn(&Status) -> bool) -> Option<Exit> {
    let started = Instant::now();
    loop {
        let exit = updates.poll();
        if exit.is_some() || done(&updates.status()) {
            return exit;
        }
        assert!(
            started.elapsed() < PATIENCE,
            "stuck on {:?}",
            updates.status()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn downloads_by_itself_then_waits_to_be_asked() {
    let fake = Fake::default();
    let downloaded = Arc::clone(&fake.downloaded);
    let mut updates = updates(fake);
    let started = Instant::now();
    while !matches!(updates.service.snapshot().state, View::Downloading(_)) {
        assert!(started.elapsed() < PATIENCE, "never started downloading");
        assert_eq!(updates.poll(), None);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(updates.status(), Status::Current);
    downloaded.store(true, Ordering::Release);
    let ready = Status::Ready {
        version: NEXT.to_owned(),
        news: news(),
    };
    until(&mut updates, |status| *status == ready);
    updates.install();
    assert_eq!(until(&mut updates, |_| false), Some(Exit::Relaunch));
}

#[test]
fn a_failed_install_says_why_and_can_be_tried_again() {
    let fake = Fake {
        broken: true,
        ..Fake::default()
    };
    fake.downloaded.store(true, Ordering::Release);
    let mut updates = updates(fake);
    until(&mut updates, |status| {
        matches!(status, Status::Ready { .. })
    });
    for _ in 0..2 {
        updates.install();
        assert!(!matches!(updates.status(), Status::Failed(_)));
        until(&mut updates, |status| matches!(status, Status::Failed(_)));
        let Status::Failed(reason) = updates.status() else {
            unreachable!()
        };
        assert_eq!(reason, "the disk is full");
    }
}

#[test]
fn opens_the_download_when_it_cannot_replace_itself() {
    let opened = Arc::default();
    let mut updates = updates(Fake {
        opened: Some(Arc::clone(&opened)),
        ..Fake::default()
    });
    let elsewhere = Status::Elsewhere {
        version: NEXT.to_owned(),
        news: news(),
    };
    until(&mut updates, |status| *status == elsewhere);
    updates.install();
    let exit = until(&mut updates, |status| {
        assert_eq!(*status, elsewhere);
        !opened.lock().unwrap().is_empty()
    });
    assert_eq!(exit, None);
    assert_eq!(*opened.lock().unwrap(), [DOWNLOAD]);
}

#[test]
fn closing_the_app_waits_for_the_update_to_install() {
    let installed = Arc::new(AtomicBool::new(false));
    let fake = Fake {
        left_behind: Some(Arc::clone(&installed)),
        ..Fake::default()
    };
    fake.downloaded.store(true, Ordering::Release);
    let mut updates = updates(fake);
    until(&mut updates, |status| {
        matches!(status, Status::Ready { .. })
    });
    updates.quitting();
    updates.finish_quitting();
    assert!(installed.load(Ordering::Acquire));
}

#[test]
fn an_old_failure_does_not_hide_a_newer_version() {
    let fake = Fake::default();
    fake.downloaded.store(true, Ordering::Release);
    let mut updates = updates(fake);
    updates.fail(Some("0.1.7".to_owned()), "it crashed".to_owned());
    until(&mut updates, |status| {
        matches!(status, Status::Ready { .. })
    });
    updates.fail(Some(NEXT.to_owned()), "it crashed".to_owned());
    assert_eq!(updates.status(), Status::Failed("it crashed".to_owned()));
}

#[test]
fn builds_that_are_not_releases_never_update() {
    assert!(Updates::start(Path::new("unused"), Arc::new(|| {})).is_none());
}
