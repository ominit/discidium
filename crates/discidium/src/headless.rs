use std::sync::Arc;

use discidium_outside::PluginProcess;
use rune::{Env, HourCycle, Runtime};
use tokio::runtime::Handle;

use crate::state::{Backend, Pictures, State};

pub(crate) fn offline(runtime: Handle) -> Backend {
    Backend {
        runtime,
        wake: Arc::new(|| {}),
        keychain: false,
        notifications: false,
        activity: crate::activity::Activity::default(),
        detect_game: |_| None,
        audio: false,
        pictures: Pictures::Off,
        settings: crate::settings::Store::default(),
        data_dir: None,
        replay: None,
        recorder: None,
        updates: None,
        web_app: None,
        plugins: PluginProcess::new(discidium_outside::on_a_thread(), None),
    }
}

pub(crate) fn open(backend: Backend) -> Runtime<State> {
    let mut rt = crate::window(&crate::placement::Placement::default())
        .init(move || State::new(backend))
        .headless_runtime(crate::placement::DEFAULT_SIZE, Env::new(true, 1.0));
    rt.set_system_hour_cycle(HourCycle::H24);
    rt
}

#[cfg(feature = "headless")]
pub fn replay(runtime: Handle, server: discidium_replay::FakeDiscord) -> Runtime<State> {
    open(Backend {
        replay: Some(Arc::new(server)),
        ..offline(runtime)
    })
}
