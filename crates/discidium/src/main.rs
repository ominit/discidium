mod activity;
mod cookies;
#[cfg(test)]
mod demo;
mod format;
mod games;
mod images;
mod keychain;
mod markdown;
mod notify;
mod options;
mod palette;
mod settings;
mod snapshot;
mod state;
mod switcher;
mod view;
mod web_build;

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use discidium_core::http::WEB_APP;
use discidium_replay::{FakeDiscord, Recorder, Recording};
use rune::{App, AppSpec, ColorScheme};
use tracing::error;
use tracing_subscriber::EnvFilter;

use crate::activity::Activity;
use crate::options::Options;
use crate::state::{Backend, State, Wake};

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            error!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn start() -> Result<(), String> {
    let options = Options::parse(rune::extra_args())?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|error| format!("could not start the async runtime: {error}"))?;
    let demo = options.replay.as_deref() == Some(std::path::Path::new("demo"));
    let replay = options
        .replay
        .as_deref()
        .map(|path| {
            let recording = load_recording(path)?;
            runtime
                .block_on(FakeDiscord::start(&recording))
                .map_err(|error| format!("could not start the replay server: {error}"))
        })
        .transpose()?;
    let recorder = options
        .record
        .as_deref()
        .map(|path| {
            Recorder::create(path)
                .map(Arc::new)
                .map_err(|error| format!("could not create {}: {error}", path.display()))
        })
        .transpose()?;

    let web_app = replay.is_none().then(|| WEB_APP.to_owned());
    let app = App::new(spec())
        .app_id("discidium")
        .color_scheme(ColorScheme::Dark);
    let handle = app.handle();
    let wake: Wake = Arc::new(move || handle.wake());
    let backend = Backend {
        runtime: runtime.handle().clone(),
        wake,
        keychain: replay.is_none(),
        notifications: true,
        activity: Activity::system(),
        fetch_images: !demo,
        settings: crate::settings::Store::system(),
        cookies: if replay.is_none() {
            cookies::system_path()
        } else {
            None
        },
        replay,
        web_app,
        recorder,
    };
    app.init(move || State::new(backend)).run();
    drop(runtime);
    Ok(())
}

fn load_recording(path: &Path) -> Result<Recording, String> {
    if path == Path::new("demo") {
        return Ok(Recording::demo());
    }
    Recording::load(path).map_err(|error| format!("could not read {}: {error}", path.display()))
}

pub fn spec() -> AppSpec<State> {
    let mut spec = AppSpec::new(
        "Discidium",
        (1200.0, 760.0),
        || unreachable!("the state comes from App::init"),
        view::view,
    );
    spec.min_size = Some((720.0, 480.0));
    spec.poll = Some(|state, _elapsed, tx| state.poll(tx));
    spec.on_key = Some(|state, event, _tx| state.shortcut(event));
    spec
}
