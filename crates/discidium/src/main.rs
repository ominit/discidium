mod activity;
mod captcha;
mod cookies;
#[cfg(test)]
mod demo;
mod emoji;
mod form;
mod format;
mod games;
mod gifs;
mod icons;
mod images;
mod keychain;
mod links;
mod markdown;
mod notify;
mod options;
mod palette;
mod private_file;
mod settings;
mod shortcodes;
mod snapshot;
mod state;
mod switcher;
mod view;
mod web_app;

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use directories::ProjectDirs;
use discidium_core::http::WebApp;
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

    rune::text::add_font(include_bytes!("../assets/emoji/TwitterColorEmoji.ttf").as_slice());
    let web_app = replay.is_none().then(WebApp::default);
    let app = App::new(spec())
        .app_id("discidium")
        .emoji_family("Twitter Color Emoji")
        .color_scheme(ColorScheme::Dark);
    let handle = app.handle();
    let wake: Wake = Arc::new(move || handle.wake());
    let backend = Backend {
        runtime: runtime.handle().clone(),
        wake,
        keychain: replay.is_none(),
        notifications: true,
        activity: Activity::system(),
        audio: true,
        fetch_images: !demo,
        settings: crate::settings::Store::system(),
        data_dir: ProjectDirs::from("", "", "discidium")
            .filter(|_| replay.is_none())
            .map(|dirs| dirs.data_local_dir().to_owned()),
        replay,
        web_app,
        recorder,
    };
    let app = app
        .on_focus(|state: &mut State, focused, _tx| state.window_focus(focused))
        .on_quit(|state, _tx| state.quit());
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
