mod activity;
mod captcha;
mod capture_pixels;
mod clock;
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
mod markdown;
mod notify;
mod options;
mod palette;
mod permissions;
mod placement;
mod plugins;
mod private_file;
mod screens;
mod settings;
#[cfg(all(windows, feature = "self-update"))]
mod setup;
mod shortcodes;
mod snapshot;
mod spelling;
mod state;
mod stream_audio;
mod submenus;
mod switcher;
mod unsent;
mod view;
mod web_app;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use directories::ProjectDirs;
use discidium_core::http::WebApp;
use discidium_outside::{PluginProcess, this_program};
use discidium_replay::{FakeDiscord, Recorder, Recording};
use discidium_update::{APP_ID, NAME, Updates};
use rune::{App, AppSpec, ColorScheme};
use tracing::{error, warn};
use tracing_subscriber::EnvFilter;

use crate::activity::Activity;
use crate::options::Options;
pub use crate::state::State;
use crate::state::{Backend, Pictures, Wake};

#[cfg(any(test, feature = "headless"))]
mod headless;
#[cfg(feature = "headless")]
pub use headless::replay;

fn data_dir() -> Option<PathBuf> {
    ProjectDirs::from("", "", "discidium").map(|dirs| dirs.data_local_dir().to_owned())
}

pub fn run() -> ExitCode {
    if discidium_outside::run_if_asked() {
        return ExitCode::SUCCESS;
    }
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    #[cfg(all(windows, feature = "self-update"))]
    if let Some(found) = discidium_update::Setup::found() {
        setup::run(found);
        return ExitCode::SUCCESS;
    }
    discidium_update::run_if_asked(data_dir);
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
    if let Err(error) = rune_notify::register(&rune_notify::Identity::new(APP_ID, NAME)) {
        warn!(error, "could not register for notifications");
    }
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
    let data_dir = data_dir();
    let placement =
        placement::Placement::load(data_dir.as_ref().map(|dir| dir.join("window.json")));
    let app = window(&placement)
        .app_id(APP_ID)
        .emoji_family("Twitter Color Emoji")
        .color_scheme(ColorScheme::Dark);
    let handle = app.handle();
    let wake: Wake = Arc::new(move || handle.wake());
    let data_dir = data_dir.filter(|_| replay.is_none());
    let backend = Backend {
        updates: data_dir
            .as_deref()
            .and_then(|dir| Updates::start(dir, Arc::clone(&wake))),
        runtime: runtime.handle().clone(),
        activity: Activity::system(Arc::clone(&wake)),
        detect_game: discidium_core::running_game,
        wake,
        keychain: replay.is_none(),
        notifications: true,
        audio: true,
        pictures: if demo {
            Pictures::MadeUp
        } else {
            Pictures::Real
        },
        settings: crate::settings::Store::system(),
        plugins: PluginProcess::new(
            this_program(),
            data_dir.as_ref().map(|dir| dir.join("compiled-plugins")),
        ),
        data_dir,
        replay,
        web_app,
        recorder,
    };
    let app = app
        .on_focus(|state: &mut State, focused, _tx| state.window_focus(focused))
        .on_quit(|state, _tx| state.quit());
    let shortcuts = app.handle();
    app.init(move || {
        let mut state = State::new(backend);
        state.placement = placement;
        state.talk.app = Some(shortcuts);
        state
    })
    .run();
    drop(runtime);
    Ok(())
}

fn load_recording(path: &Path) -> Result<Recording, String> {
    if path == Path::new("demo") {
        return Ok(Recording::demo());
    }
    Recording::load(path).map_err(|error| format!("could not read {}: {error}", path.display()))
}

fn window(placement: &placement::Placement) -> App<State> {
    let mut spec = AppSpec::new(
        NAME,
        placement.size(),
        || unreachable!("the state comes from App::init"),
        |state: &State, cx| {
            state.placement.view(cx);
            view::view(state, cx)
        },
    );
    spec.min_size = Some(placement::MIN_SIZE);
    spec.poll = Some(|state, _elapsed, tx| state.poll(tx));
    spec.on_key = Some(|state, event, tx| state.shortcut(event, tx));
    placement
        .restore(App::new(spec))
        .titlebar(view::title_bar::frame())
        .on_modifiers(|state: &mut State, mods, tx| state.hold_shift(mods.shift, tx))
        .on_field_menu(State::open_field_menu)
}
