use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use discidium_outside::Warning;
use discidium_update::{Exit, Status};
use tokio::task::JoinHandle;

use super::*;
use crate::plugins::folder_of;

struct Check(JoinHandle<()>);

impl Drop for Check {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(PartialEq, Eq)]
struct Checked {
    version: String,
    plugins: Vec<(String, u64)>,
}

#[derive(Clone)]
pub(crate) struct Service {
    updates: Rc<RefCell<Updates>>,
    windows: Arc<Mutex<BTreeMap<u64, Wake>>>,
}

impl Service {
    pub fn start(dir: &std::path::Path) -> Option<Self> {
        let windows = Arc::new(Mutex::new(BTreeMap::<u64, Wake>::new()));
        let targets = Arc::clone(&windows);
        let updates = Updates::start(
            dir,
            Arc::new(move || {
                for wake in targets
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .values()
                {
                    wake();
                }
            }),
        )?;
        Some(Self {
            updates: Rc::new(RefCell::new(updates)),
            windows,
        })
    }
}

#[derive(Default)]
pub struct Updating {
    pub(super) service: Option<Service>,
    pub status: Status,
    pub menu: Popover,
    checked: Option<Checked>,
    check: Option<Check>,
    checks: u64,
    pub plugin_warnings: Vec<Warning>,
}

impl Updating {
    pub(super) fn new(service: Option<Service>, id: u64, wake: &Wake) -> Self {
        if let Some(service) = &service {
            service
                .windows
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(id, Arc::clone(wake));
        }
        Self {
            service,
            ..Self::default()
        }
    }

    pub fn closing(&mut self, id: u64) {
        self.check = None;
        let Some(service) = &self.service else {
            return;
        };
        let mut windows = service
            .windows
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        windows.remove(&id);
        let last = windows.is_empty();
        drop(windows);
        if !last {
            self.service = None;
        } else if !rune::session_ending() {
            service.updates.borrow_mut().quitting();
        }
    }

    pub fn finish_quitting(&mut self) {
        if let Some(service) = &self.service {
            service.updates.borrow_mut().finish_quitting();
        }
    }

    pub fn focus(&mut self, focused: bool) {
        if let Some(service) = &self.service {
            service.updates.borrow_mut().focus(focused);
        }
    }

    fn install(&mut self) {
        self.check = None;
        if let Some(service) = &self.service {
            service.updates.borrow_mut().install();
        }
    }

    pub(super) fn warned(&mut self, check: u64, warnings: Vec<Warning>) {
        if check == self.checks {
            self.plugin_warnings = warnings;
        }
    }

    pub fn show(&mut self, status: Status) -> bool {
        if status == self.status {
            return false;
        }
        if status == Status::Current {
            self.menu = Popover::Closed;
        }
        self.status = status;
        true
    }
}

impl State {
    pub(super) fn poll_updates(&mut self, tx: &mut Tx) -> bool {
        let Some(service) = &self.updating.service else {
            return false;
        };
        let mut updates = service.updates.borrow_mut();
        let exit = updates.poll();
        let status = updates.status();
        drop(updates);
        if let Some(exit) = exit {
            self.restart(exit, tx);
        }
        self.updating.show(status)
    }

    pub(super) fn restart(&mut self, exit: Exit, tx: &mut Tx) {
        self.stores.calls.borrow_mut().begin_restart();
        match exit {
            Exit::Relaunch => tx.relaunch(),
            Exit::Quit => tx.quit(),
        }
    }

    pub(super) fn check_plugins_ahead(&mut self) {
        let Status::Ready { version, .. } = &self.updating.status else {
            return;
        };
        let plugins = self.plugins.outside_running();
        if self
            .updating
            .checked
            .as_ref()
            .is_some_and(|checked| checked.version == *version && checked.plugins == plugins)
        {
            return;
        }
        let folders: Vec<_> = self
            .plugins
            .folder()
            .into_iter()
            .flat_map(|folder| plugins.iter().map(|(id, _)| folder.join(folder_of(id))))
            .collect();
        let checked = Checked {
            version: version.clone(),
            plugins,
        };
        let updating = &mut self.updating;
        updating.checked = Some(checked);
        updating.plugin_warnings.clear();
        updating.check = None;
        updating.checks += 1;
        let next = updating
            .service
            .as_ref()
            .and_then(|service| service.updates.borrow().next_version());
        let Some(next) = next.filter(|_| !folders.is_empty()) else {
            return;
        };
        let check = updating.checks;
        let inbox = self.inbox_tx.clone();
        let wake = Arc::clone(&self.backend.wake);
        updating.check = Some(Check(self.backend.runtime.spawn(async move {
            match discidium_outside::warnings(next, &folders).await {
                Ok(warnings) => {
                    if inbox.send(Inbox::PluginWarnings(check, warnings)).is_ok() {
                        wake();
                    }
                }
                Err(error) => warn!(%error, "could not try the plugins with the new version"),
            }
        })));
    }

    pub fn restart_to_update(&mut self) {
        self.updating.install();
    }

    pub fn download_update(&mut self) {
        self.updating.install();
    }
}
