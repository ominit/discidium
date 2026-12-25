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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Menu {
    #[default]
    Closed,
    Peeking,
    Open,
}

#[derive(Default)]
pub struct Updating {
    updates: Option<Updates>,
    pub status: Status,
    pub menu: Menu,
    pub(super) restarting: bool,
    checked: Option<Checked>,
    check: Option<Check>,
    checks: u64,
    pub plugin_warnings: Vec<Warning>,
}

impl Updating {
    pub fn new(updates: Option<Updates>) -> Self {
        Self {
            updates,
            ..Self::default()
        }
    }

    pub fn quitting(&mut self) {
        self.check = None;
        if let Some(updates) = &mut self.updates
            && !rune::session_ending()
        {
            updates.quitting();
        }
    }

    pub fn finish_quitting(&mut self) {
        if let Some(updates) = &mut self.updates {
            updates.finish_quitting();
        }
    }

    pub fn focus(&mut self, focused: bool) {
        if let Some(updates) = &mut self.updates {
            updates.focus(focused);
        }
    }

    fn install(&mut self) {
        self.check = None;
        if let Some(updates) = &mut self.updates {
            updates.install();
        }
    }

    pub(super) fn poll(&mut self, tx: &mut Tx) -> bool {
        let Some(updates) = &mut self.updates else {
            return false;
        };
        let exit = updates.poll();
        let status = updates.status();
        if let Some(exit) = exit {
            self.restart(exit, tx);
        }
        self.show(status)
    }

    pub(super) fn restart(&mut self, exit: Exit, tx: &mut Tx) {
        self.restarting = true;
        match exit {
            Exit::Relaunch => tx.relaunch(),
            Exit::Quit => tx.quit(),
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
            self.menu = Menu::Closed;
        }
        self.status = status;
        true
    }
}

impl State {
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
        let next = updating.updates.as_ref().and_then(Updates::next_version);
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

    pub fn toggle_update_menu(&mut self) {
        self.updating.menu = match self.updating.menu {
            Menu::Closed | Menu::Peeking => Menu::Open,
            Menu::Open => Menu::Closed,
        };
    }

    pub fn close_update_menu(&mut self) {
        self.updating.menu = Menu::Closed;
    }

    pub fn peek_at_update(&mut self, inside: bool) {
        self.updating.menu = match (self.updating.menu, inside) {
            (Menu::Open, _) => Menu::Open,
            (_, true) => Menu::Peeking,
            (_, false) => Menu::Closed,
        };
    }

    pub fn restart_to_update(&mut self) {
        self.updating.install();
    }

    pub fn download_update(&mut self) {
        self.updating.install();
    }
}
