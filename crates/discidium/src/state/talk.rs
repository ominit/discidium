use discidium_core::voice::Status;
use rune::{
    AppHandle, GlobalShortcutEvent, Key, KeyEvent, Shortcut, ShortcutError, ShortcutId,
    ShortcutPhase, Tx,
};

use super::{SettingsPage, State};

#[derive(Default)]
pub struct Talk {
    pub app: Option<AppHandle<State>>,
    pub(super) registered: Option<ShortcutId>,
    pub(super) requested: Option<String>,
    pub pending: bool,
    pub recording: bool,
    pub problem: Option<String>,
    key: bool,
    pointer: bool,
}

impl Talk {
    pub fn key_label(key: &str) -> String {
        key.parse::<Shortcut>().map_or_else(
            |_| "Choose a key".to_owned(),
            |key| key.keycaps().join(" + "),
        )
    }

    pub fn held(&self) -> bool {
        self.key || self.pointer
    }

    pub(super) fn release(&mut self) {
        self.key = false;
        self.pointer = false;
    }
}

impl State {
    fn can_talk(&self) -> bool {
        let voice = &self.settings.voice;
        voice.push_to_talk
            && !voice.muted
            && !voice.deafened
            && !self.voice.testing
            && !self.talk.recording
            && self
                .call()
                .is_some_and(|(_, call)| call.status == Status::Connected)
    }

    pub fn push_to_talk(&mut self, pressed: bool) {
        let before = self.talk.held();
        self.talk.pointer = pressed && self.can_talk();
        if self.talk.held() != before {
            self.refresh_audio();
        }
    }

    pub(super) fn talk_event(&mut self, event: GlobalShortcutEvent) {
        if self.talk.registered != Some(event.id)
            || self.talk.requested.as_ref() != Some(&self.settings.voice.talk_key)
        {
            return;
        }
        let before = self.talk.held();
        self.talk.key = event.phase == ShortcutPhase::Pressed && self.can_talk();
        if self.talk.held() != before {
            self.refresh_audio();
        }
    }

    pub fn talk_key_label(&self) -> String {
        Talk::key_label(&self.settings.voice.talk_key)
    }

    pub fn record_talk_key(&mut self, tx: &mut Tx) {
        self.talk.recording = !self.talk.recording;
        self.talk.problem = None;
        self.talk.release();
        self.refresh_audio();
        tx.focus("talk-key", true);
    }

    pub fn capture_talk_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.talk.recording {
            return false;
        }
        if tx.key_repeat() || matches!(event.key, Key::Modifier { .. }) {
            return true;
        }
        if event.key == Key::Escape {
            self.talk.recording = false;
            self.talk.problem = None;
            return true;
        }
        let key = if let Some(code) = tx.physical_key() {
            Shortcut::from_physical_key(code, event.mods).ok()
        } else if let Key::Function(n) = event.key {
            format!("f{n}").parse().ok()
        } else {
            None
        };
        let Some(key) = key.filter(|key| key.require_modifier().is_ok()) else {
            self.talk.problem =
                Some("Use a function key or include Ctrl, Alt or the system key.".into());
            return true;
        };
        if let Some(action) = self.settings.shortcuts.conflict(key.to_chord()) {
            self.talk.problem = Some(format!(
                "Already assigned to {action}. Choose another shortcut."
            ));
            return true;
        }
        self.talk.recording = false;
        self.talk.problem = None;
        self.change_settings(|settings| settings.voice.talk_key = key.to_string());
        true
    }

    pub(super) fn sync_talk(&mut self) -> bool {
        let in_settings = self
            .client()
            .is_some_and(|c| c.settings == Some(SettingsPage::Voice));
        let voice = &self.settings.voice;
        if !in_settings || !voice.push_to_talk {
            self.talk.recording = false;
        }
        let wanted = (voice.push_to_talk && !self.talk.recording && self.call().is_some())
            .then_some(&voice.talk_key);
        if self.talk.pending || self.talk.requested.as_ref() == wanted {
            return false;
        }
        let Some(app) = self.talk.app.clone() else {
            return false;
        };
        let key = wanted.cloned();
        let conflict = key
            .as_deref()
            .and_then(|value| value.parse::<Shortcut>().ok())
            .and_then(|key| self.settings.shortcuts.conflict(key.to_chord()));
        self.talk.requested.clone_from(&key);
        self.talk.problem = None;
        self.talk.pending = true;
        let previous = self.talk.registered.take();
        self.talk.release();
        self.refresh_audio();
        let work = move || {
            if let Some(id) = previous {
                let _ = app.unregister_shortcut(id);
            }
            let result = key.map(|key| {
                if conflict.is_some() {
                    return Err(ShortcutError::Conflict);
                }
                app.register_hold_shortcut_named(
                    key.parse()?,
                    "talk",
                    "Push to talk in Discidium",
                    |state, event, _| state.talk_event(event),
                )
            });
            app.update(move |state, _| {
                state.talk.pending = false;
                match result {
                    Some(Ok(id)) => state.talk.registered = Some(id),
                    Some(Err(problem)) => state.talk.problem = Some(reason(&problem)),
                    None => {}
                }
            });
        };
        if let Err(error) = std::thread::Builder::new()
            .name("talk-key".into())
            .spawn(work)
        {
            self.talk.pending = false;
            self.talk.problem = Some(format!("Couldn't register that shortcut: {error}"));
        }
        true
    }
}

fn reason(problem: &ShortcutError) -> String {
    match problem {
        ShortcutError::Conflict => "This shortcut is already in use. Choose a different one.".to_owned(),
        ShortcutError::Unsupported => "Your desktop doesn't support global shortcuts. Hold the button in the call panel instead.".to_owned(),
        ShortcutError::PermissionDenied => "Shortcut permission was denied. Hold the button in the call panel instead.".to_owned(),
        other @ (ShortcutError::InvalidAccelerator(_) | ShortcutError::NotRunning | ShortcutError::UnknownId | ShortcutError::Backend(_)) => format!("Couldn't register that shortcut: {other}"),
    }
}
