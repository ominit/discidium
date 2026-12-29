use std::collections::BTreeMap;

use rune::{Chord, ChordKey, ChordMod, Key, KeyEvent, KeyPlatform, Shortcut, Tx};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{SettingsPage, State};
use crate::settings::Settings;

#[derive(Clone, Copy)]
pub struct Action {
    pub id: &'static str,
    pub label: &'static str,
    default: Chord,
    run: fn(&mut State),
}

const fn action(
    id: &'static str,
    label: &'static str,
    default: Chord,
    run: fn(&mut State),
) -> Action {
    Action {
        id,
        label,
        default,
        run,
    }
}

const UP: Chord = Chord::new(ChordKey::Up).with(ChordMod::Alt);
const DOWN: Chord = Chord::new(ChordKey::Down).with(ChordMod::Alt);
const LEFT: Chord = Chord::new(ChordKey::Left).with(ChordMod::Alt);
const RIGHT: Chord = Chord::new(ChordKey::Right).with(ChordMod::Alt);

const fn primary(c: char) -> Chord {
    Chord::new(ChordKey::Char(c)).with(ChordMod::Primary)
}

pub const SWITCHER: Action = action(
    "switcher",
    "Quick switcher",
    primary('k'),
    State::toggle_switcher,
);
const BACK: Action = action("back", "Go back", LEFT, State::go_back);
const FORWARD: Action = action("forward", "Go forward", RIGHT, State::go_forward);

pub const GROUPS: &[(&str, &[Action])] = &[
    ("Navigation", &[SWITCHER, BACK, FORWARD]),
    (
        "Channels and servers",
        &[
            action("previous-channel", "Previous channel", UP, |s| {
                s.step_channel(false, false)
            }),
            action("next-channel", "Next channel", DOWN, |s| {
                s.step_channel(true, false)
            }),
            action(
                "previous-unread",
                "Previous unread channel",
                UP.with(ChordMod::Shift),
                |s| s.step_channel(false, true),
            ),
            action(
                "next-unread",
                "Next unread channel",
                DOWN.with(ChordMod::Shift),
                |s| s.step_channel(true, true),
            ),
            action(
                "previous-server",
                "Previous server",
                UP.with(ChordMod::Ctrl),
                |s| s.step_guild(false),
            ),
            action(
                "next-server",
                "Next server",
                DOWN.with(ChordMod::Ctrl),
                |s| s.step_guild(true),
            ),
        ],
    ),
    (
        "Voice",
        &[
            action(
                "mute",
                "Toggle mute",
                primary('m').with(ChordMod::Shift),
                State::toggle_microphone,
            ),
            action(
                "deafen",
                "Toggle deafen",
                primary('d').with(ChordMod::Shift),
                State::toggle_deafen,
            ),
        ],
    ),
];

fn actions() -> impl Iterator<Item = Action> {
    GROUPS.iter().flat_map(|(_, group)| group.iter().copied())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shortcuts(BTreeMap<&'static str, Chord>);

impl Serialize for Shortcuts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(id, chord)| (id, chord.to_string())))
    }
}

impl<'de> Deserialize<'de> for Shortcuts {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let saved = BTreeMap::<String, String>::deserialize(deserializer)?;
        let mut shortcuts = Self::default();
        for action in actions() {
            if let Some(value) = saved.get(action.id)
                && let Ok(chord) = Chord::parse(value)
            {
                shortcuts.bind(action, chord);
            }
        }
        while let Some(id) = shortcuts
            .0
            .iter()
            .find_map(|(&id, &chord)| shortcuts.conflict_except(chord, id).map(|_| id))
        {
            shortcuts.0.remove(id);
        }
        Ok(shortcuts)
    }
}

impl Shortcuts {
    pub fn chord(&self, action: Action) -> Chord {
        self.0.get(action.id).copied().unwrap_or(action.default)
    }

    pub fn customized(&self) -> bool {
        !self.0.is_empty()
    }

    fn bind(&mut self, action: Action, chord: Chord) {
        if action.default.same_keys(&chord, KeyPlatform::current()) {
            self.0.remove(action.id);
        } else {
            self.0.insert(action.id, chord);
        }
    }

    fn bindings(&self, platform: KeyPlatform) -> impl Iterator<Item = (Action, Chord)> {
        let browser = [
            (BACK, Chord::new(ChordKey::BrowserBack)),
            (FORWARD, Chord::new(ChordKey::BrowserForward)),
        ];
        let mac = [(BACK, primary('[')), (FORWARD, primary(']'))];
        browser
            .into_iter()
            .chain(mac.into_iter().filter(move |(action, _)| {
                platform == KeyPlatform::Mac && !self.0.contains_key(action.id)
            }))
            .chain(actions().map(|action| (action, self.chord(action))))
    }

    pub fn conflict(&self, chord: Chord) -> Option<&'static str> {
        self.conflict_except(chord, "")
    }

    fn conflict_except(&self, chord: Chord, except: &str) -> Option<&'static str> {
        if chord.key() == ChordKey::Escape {
            return Some("Cancel");
        }
        let platform = KeyPlatform::current();
        self.bindings(platform).find_map(|(action, bound)| {
            (action.id != except && bound.same_keys(&chord, platform)).then_some(action.label)
        })
    }
}

impl Settings {
    fn talk_chord(&self) -> Option<Chord> {
        let voice = &self.voice;
        if !voice.push_to_talk {
            return None;
        }
        voice
            .talk_key
            .parse::<Shortcut>()
            .ok()
            .map(|key| key.to_chord())
    }

    pub fn reset_conflict(&self) -> Option<&'static str> {
        Shortcuts::default().conflict(self.talk_chord()?)
    }
}

pub struct Capture {
    pub id: &'static str,
    pub problem: Option<String>,
}

fn recorded_chord(event: &KeyEvent, tx: &Tx) -> Option<Chord> {
    let mut chord = if matches!(&event.key, Key::Text(_) | Key::Command(_) | Key::Dead(_)) {
        let c = tx
            .key_base()
            .or_else(|| rune::dom_key(&event.key)?.chars().next())?;
        Chord::new(ChordKey::Char(c))
    } else {
        Chord::parse(&rune::dom_key(&event.key)?).ok()?
    };
    let mods = event.mods;
    for (held, modifier) in [
        (mods.ctrl, ChordMod::Ctrl),
        (mods.logo, ChordMod::Super),
        (mods.cmd && !mods.ctrl && !mods.logo, ChordMod::Primary),
        (mods.alt, ChordMod::Alt),
        (mods.shift, ChordMod::Shift),
        (tx.key_modifier_state().hyper(), ChordMod::Hyper),
    ] {
        if held {
            chord = chord.with(modifier);
        }
    }
    chord.matches_tx(event, tx).then_some(chord)
}

impl State {
    pub fn start_capture(&mut self, action: Action) {
        if let Some(client) = self.client_mut() {
            client.shortcut_capture = Some(Capture {
                id: action.id,
                problem: None,
            });
        }
    }

    pub fn input_shortcut(&mut self, event: &KeyEvent, tx: &Tx) -> bool {
        let navigation = event.mods.alt
            && (matches!(event.key, Key::Up | Key::Down)
                || (matches!(event.key, Key::Left | Key::Right)
                    && tx.focused() == Some(crate::view::MESSAGE_BOX)
                    && self
                        .client()
                        .is_some_and(|client| client.composer.text.is_empty())));
        (event.key == Key::Escape || navigation) && self.shortcut(event, tx)
    }

    pub fn shortcut(&mut self, event: &KeyEvent, tx: &Tx) -> bool {
        if event.key == Key::Escape {
            return self.escape();
        }
        let Some((action, _)) = self
            .settings
            .shortcuts
            .bindings(tx.key_platform())
            .find(|(_, chord)| chord.matches_tx(event, tx))
        else {
            return false;
        };
        if !tx.key_repeat() {
            (action.run)(self);
        }
        true
    }

    pub fn capture_shortcut(&mut self, action: Action, event: &KeyEvent, tx: &Tx) -> bool {
        if !self.client().is_some_and(|client| {
            client.settings == Some(SettingsPage::Shortcuts)
                && client
                    .shortcut_capture
                    .as_ref()
                    .is_some_and(|capture| capture.id == action.id)
        }) {
            return false;
        }
        if tx.key_repeat() || matches!(event.key, Key::Modifier { .. }) {
            return true;
        }
        if event.key == Key::Escape {
            self.cancel_capture(action);
            return true;
        }
        let problem = if let Some(chord) = recorded_chord(event, tx) {
            let conflict = self
                .settings
                .shortcuts
                .conflict_except(chord, action.id)
                .or_else(|| {
                    self.settings
                        .talk_chord()
                        .filter(|key| key.same_keys(&chord, tx.key_platform()))
                        .map(|_| "Push to talk")
                });
            if let Some(owner) = conflict {
                format!(
                    "{} is already assigned to {owner}. Try another shortcut.",
                    chord.label()
                )
            } else {
                self.cancel_capture(action);
                self.change_settings(|settings| settings.shortcuts.bind(action, chord));
                return true;
            }
        } else {
            "Can't use that key. Try another shortcut.".to_owned()
        };
        if let Some(capture) = self
            .client_mut()
            .and_then(|client| client.shortcut_capture.as_mut())
        {
            capture.problem = Some(problem);
        }
        true
    }

    pub fn cancel_capture(&mut self, action: Action) {
        if let Some(client) = self.client_mut()
            && client
                .shortcut_capture
                .as_ref()
                .is_some_and(|capture| capture.id == action.id)
        {
            client.shortcut_capture = None;
        }
    }
}
