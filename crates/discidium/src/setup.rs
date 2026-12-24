use std::path::PathBuf;

use discidium_update::{APP_ID, Setup};
use rune::{App, AppHandle, AppSpec, ColorScheme, FileDialogOptions, Tx, WindowOptions};

use crate::view;

pub struct Installer {
    pub setup: Setup,
    pub installing: bool,
    pub problem: Option<String>,
    handle: AppHandle<Self>,
}

impl Installer {
    pub fn choose_folder(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Choose where to install Discidium".to_owned(),
            ..FileDialogOptions::default()
        };
        tx.open_folder(options, |s: &mut Self, answer, _tx| match answer {
            Ok(Some(folder)) => s.install_under(folder),
            Ok(None) => {}
            Err(error) => s.problem = Some(format!("Couldn't open the folder picker: {error}")),
        });
    }

    fn install_under(&mut self, folder: PathBuf) {
        self.problem = self.setup.install_under(&folder).err();
    }

    pub fn install(&mut self) {
        self.installing = true;
        self.problem = None;
        let work = self.setup.installer();
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let done = work();
            handle.update(move |s, tx| match done {
                Ok(()) => tx.quit(),
                Err(problem) => {
                    s.installing = false;
                    s.problem = Some(problem);
                }
            });
        });
    }
}

pub fn run(setup: Setup) {
    let mut spec = AppSpec::new(
        "Install Discidium",
        (520.0, 380.0),
        || unreachable!("the state comes from App::init"),
        view::setup::view,
    );
    spec.min_size = Some(spec.size);
    let mut options = WindowOptions::default();
    options.resizable = false;
    let app = App::new(spec)
        .window_options(options)
        .titlebar(view::title_bar::frame())
        .app_id(APP_ID)
        .centered()
        .color_scheme(ColorScheme::Dark);
    let handle = app.handle();
    app.init(move || Installer {
        setup,
        installing: false,
        problem: None,
        handle,
    })
    .run();
}
