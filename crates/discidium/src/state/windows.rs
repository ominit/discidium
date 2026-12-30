use std::cell::{Ref, RefMut};
use std::collections::BTreeMap;

use rune::{App, AppHandle, WindowSpec};

use super::*;

struct Window {
    accounts: Vec<SavedAccount>,
    pending: Option<Account>,
    inbox: Sender<Inbox>,
    wake: Wake,
    app: Option<AppHandle<State>>,
}

#[derive(Default)]
struct Registry {
    open: BTreeMap<u64, Window>,
    parked: Vec<Parked>,
    next: u64,
    revision: u64,
    settings: Option<Settings>,
}

pub(super) struct Windows {
    pub id: u64,
    registry: Rc<RefCell<Registry>>,
    seen: u64,
}

impl Registry {
    fn changed(&mut self, source: u64) {
        self.revision += 1;
        for (&id, window) in &self.open {
            if id != source {
                (window.wake)();
            }
        }
    }

    fn route_notifications(&self) {
        let destinations = self
            .open
            .iter()
            .map(|(&id, window)| (id, (window.inbox.clone(), Arc::clone(&window.wake))));
        notify::on_click(destinations.collect());
    }
}

impl Windows {
    pub fn join(parent: Option<&State>, backend: &Backend, inbox: Sender<Inbox>) -> Self {
        let registry = parent
            .map(|state| Rc::clone(&state.windows.registry))
            .unwrap_or_default();
        let mut group = registry.borrow_mut();
        let id = group.next;
        group.next += 1;
        group.open.insert(
            id,
            Window {
                accounts: Vec::new(),
                pending: None,
                inbox,
                wake: Arc::clone(&backend.wake),
                app: None,
            },
        );
        if backend.notifications {
            group.route_notifications();
        }
        let seen = group.revision;
        drop(group);
        Self { id, registry, seen }
    }

    pub fn parked(&self) -> Ref<'_, Vec<Parked>> {
        Ref::map(self.registry.borrow(), |group| &group.parked)
    }

    pub fn parked_mut(&self) -> RefMut<'_, Vec<Parked>> {
        RefMut::map(self.registry.borrow_mut(), |group| {
            group.changed(self.id);
            &mut group.parked
        })
    }

    pub fn take(&self, index: usize) -> Option<Parked> {
        if index >= self.parked().len() {
            return None;
        }
        Some(self.parked_mut().remove(index))
    }

    pub fn track(&self, accounts: Vec<SavedAccount>, pending: Option<Account>) {
        if let Some(window) = self.registry.borrow_mut().open.get_mut(&self.id) {
            window.accounts = accounts;
            window.pending = pending;
        }
    }

    pub fn saved(&self) -> Vec<SavedAccount> {
        let group = self.registry.borrow();
        group
            .open
            .values()
            .flat_map(|window| window.accounts.iter().cloned())
            .chain(group.parked.iter().map(|parked| parked.saved.clone()))
            .collect()
    }

    pub fn activate(&self, activation: Option<String>) {
        let group = self.registry.borrow();
        if let Some(app) = group
            .open
            .get(&self.id)
            .and_then(|window| window.app.as_ref())
        {
            match activation {
                Some(token) => app.activate(token),
                None => app.open(),
            }
        }
    }

    pub fn focus_other(&self, account: &Account) -> bool {
        let group = self.registry.borrow();
        let Some((_, window)) = group.open.iter().find(|(id, window)| {
            **id != self.id
                && window
                    .accounts
                    .iter()
                    .map(|other| &other.account)
                    .chain(window.pending.as_ref())
                    .any(|other| same_account(account, other))
        }) else {
            return false;
        };
        if let Some(app) = &window.app {
            app.open();
        }
        true
    }

    pub fn publish(&self, settings: &Settings) {
        let mut group = self.registry.borrow_mut();
        group.settings = Some(settings.shared());
        group.changed(self.id);
    }

    pub fn settings(&self) -> Option<Settings> {
        self.registry.borrow().settings.clone()
    }
}

pub(super) fn same_account(a: &Account, b: &Account) -> bool {
    a.token == b.token || a.user_id().is_some_and(|id| Some(id) == b.user_id())
}

impl State {
    pub(crate) fn attach(&mut self, app: AppHandle<Self>) {
        if let Some(window) = self
            .windows
            .registry
            .borrow_mut()
            .open
            .get_mut(&self.windows.id)
        {
            window.app = Some(app.clone());
        }
        self.talk.app = Some(app);
    }

    pub fn account_revision(&self) -> u64 {
        self.windows.registry.borrow().revision
    }

    pub(super) fn sync_windows(&mut self) -> bool {
        let revision = self.account_revision();
        if self.windows.seen == revision {
            return false;
        }
        self.windows.seen = revision;
        if let Some(settings) = self.windows.settings() {
            self.apply_shared_settings(settings);
        }
        true
    }

    pub fn pop_out_account(&mut self, index: usize) {
        let Some((key, app)) = self.account_window(index) else {
            return;
        };
        rune::open_window(WindowSpec::from_app(key, app));
    }

    pub(super) fn account_window(&mut self, index: usize) -> Option<(String, App<Self>)> {
        let account = self.windows.take(index)?;
        self.close_user_card();
        self.sync_windows();
        self.track_accounts();
        let app = crate::window(&crate::placement::Placement::default());
        let handle = app.handle();
        let wake: Wake = Arc::new(move || handle.wake());
        let backend = Backend {
            runtime: self.backend.runtime.clone(),
            keychain: self.backend.keychain,
            notifications: self.backend.notifications,
            activity: Activity::system(Arc::clone(&wake)),
            wake,
            detect_game: self.backend.detect_game,
            audio: self.backend.audio,
            pictures: self.backend.pictures,
            settings: self.backend.settings.clone(),
            data_dir: self.backend.data_dir.clone(),
            replay: self.backend.replay.clone(),
            recorder: self.backend.recorder.clone(),
            updates: self.updating.service.clone(),
            web_app: self.backend.web_app.clone(),
            plugins: Arc::clone(&self.backend.plugins),
        };
        let mut next = Self::build(backend, Some(self));
        next.attach(app.handle());
        let key = format!("account-{}", next.windows.id);
        next.opening = Some(account);
        next.track_accounts();
        let handle = app.handle();
        let app = app
            .with_state(next)
            .on_ready(move |_| {
                handle.update(|state, _| {
                    if let Some(account) = state.opening.take() {
                        state.start_saved(account, None);
                    }
                })
            })
            .on_open_failed(|state, reason, _| {
                warn!(reason, "could not open the account window");
                let group = state.windows.registry.borrow();
                if let Some(app) = group.open.values().find_map(|window| window.app.as_ref()) {
                    app.update(|state, _| {
                        state.notify_problem("Couldn't open a new window.".into())
                    });
                }
            });
        Some((key, app))
    }

    pub(super) fn release_window(&mut self) -> bool {
        let last = self.windows.registry.borrow().open.len() == 1;
        if !last {
            self.cancel_replacement();
            let pending = self.client().is_some_and(ClientScreen::signing_in);
            if !pending
                && let Some(current) = self.set_current_aside().or_else(|| self.opening.take())
            {
                self.windows.parked_mut().push(current);
            }
            for pending in self.awaiting_properties.take().unwrap_or_default() {
                if !pending.save_on_connect {
                    self.windows.parked_mut().push(pending.account);
                }
            }
        }
        let mut group = self.windows.registry.borrow_mut();
        group.open.remove(&self.windows.id);
        if self.backend.notifications {
            group.route_notifications();
        }
        last
    }
}
