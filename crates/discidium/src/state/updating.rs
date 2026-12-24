use discidium_update::{Exit, Status};

use super::*;

#[derive(Default)]
pub struct Updating {
    updates: Option<Updates>,
    pub status: Status,
    pub open: bool,
}

impl Updating {
    pub fn new(updates: Option<Updates>) -> Self {
        Self {
            updates,
            ..Self::default()
        }
    }

    pub fn quitting(&mut self) {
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
        if let Some(updates) = &mut self.updates {
            updates.install();
        }
    }

    pub(super) fn poll(&mut self, tx: &mut Tx) -> bool {
        let Some(updates) = &mut self.updates else {
            return false;
        };
        match updates.poll() {
            Some(Exit::Relaunch) => tx.relaunch(),
            Some(Exit::Quit) => tx.quit(),
            None => {}
        }
        let status = updates.status();
        self.show(status)
    }

    pub fn show(&mut self, status: Status) -> bool {
        if status == self.status {
            return false;
        }
        self.open &= status != Status::Current;
        self.status = status;
        true
    }
}

impl State {
    pub fn toggle_update_menu(&mut self) {
        self.updating.open = !self.updating.open;
    }

    pub fn close_update_menu(&mut self) {
        self.updating.open = false;
    }

    pub fn unsent(&self) -> bool {
        self.everyone().any(ClientScreen::unsent)
    }

    pub fn restart_to_update(&mut self) {
        if self.call().is_none() {
            self.updating.install();
        }
    }

    pub fn download_update(&mut self) {
        self.updating.install();
    }
}

impl ClientScreen {
    fn unsent(&self) -> bool {
        !self.composer.text.trim().is_empty()
            || self.drafts.values().any(Unsent::is_written)
            || !self.files.is_empty()
            || self.uploading > 0
    }
}
