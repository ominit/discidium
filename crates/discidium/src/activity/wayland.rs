use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tracing::{debug, info};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::{
    Event as NotificationEvent, ExtIdleNotificationV1,
};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;

use crate::state::Wake;

const THRESHOLD: Duration = Duration::from_secs(30);

struct Watcher {
    wake: Wake,
    idle_since: Arc<Mutex<Option<Instant>>>,
}

impl Dispatch<WlRegistry, GlobalListContents> for Watcher {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as wayland_client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for Watcher {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: <WlSeat as wayland_client::Proxy>::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtIdleNotifierV1, ()> for Watcher {
    fn event(
        _: &mut Self,
        _: &ExtIdleNotifierV1,
        _: <ExtIdleNotifierV1 as wayland_client::Proxy>::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for Watcher {
    fn event(
        state: &mut Self,
        _: &ExtIdleNotificationV1,
        event: NotificationEvent,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut idle_since = state
            .idle_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if matches!(event, NotificationEvent::Idled) {
            debug!("the system went idle");
            *idle_since = Some(
                Instant::now()
                    .checked_sub(THRESHOLD)
                    .unwrap_or_else(Instant::now),
            );
        } else if matches!(event, NotificationEvent::Resumed) {
            debug!("the system is active again");
            *idle_since = None;
        }
        drop(idle_since);
        (state.wake)();
    }
}

pub fn watch(idle_since: Arc<Mutex<Option<Instant>>>, wake: Wake) -> bool {
    let Ok(connection) = Connection::connect_to_env() else {
        return false;
    };
    let Ok((globals, mut queue)) = registry_queue_init::<Watcher>(&connection) else {
        return false;
    };
    let handle = queue.handle();
    let Ok(seat) = globals.bind::<WlSeat, _, _>(&handle, 1..=1, ()) else {
        return false;
    };
    let Ok(notifier) = globals.bind::<ExtIdleNotifierV1, _, _>(&handle, 1..=1, ()) else {
        return false;
    };
    let threshold = u32::try_from(THRESHOLD.as_millis()).unwrap_or(u32::MAX);
    let notification = notifier.get_idle_notification(threshold, &seat, &handle, ());
    let mut watcher = Watcher { idle_since, wake };
    let spawned = std::thread::Builder::new()
        .name("idle-watch".to_owned())
        .spawn(move || {
            let _alive = (connection, seat, notifier, notification);
            while queue.blocking_dispatch(&mut watcher).is_ok() {}
            *watcher
                .idle_since
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
            (watcher.wake)();
        });
    if spawned.is_ok() {
        info!("watching system idle through ext-idle-notify");
    }
    spawned.is_ok()
}

pub fn mutter_idle() -> Option<Duration> {
    const MONITOR: &str = "org.gnome.Mutter.IdleMonitor";
    const TIMEOUT: Duration = Duration::from_secs(1);
    let bus = rune_dbus::Connection::session_timeout(TIMEOUT).ok()?;
    let (ms,): (u64,) = bus
        .call(
            Some(MONITOR),
            "/org/gnome/Mutter/IdleMonitor/Core",
            Some(MONITOR),
            "GetIdletime",
            &(),
            TIMEOUT,
        )
        .ok()?;
    Some(Duration::from_millis(ms))
}
