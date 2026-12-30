mod folder;
mod held;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use discidium_core::{ClientEvent, Layers, Middleware};
use discidium_plugin::{Ask, Host, Kind, Message, Moment, Plugin, Reach, Slot, Values};
use rune::TextEdit;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use self::folder::Stamp;
pub use self::folder::{Found, FoundPlugin, Open, folder_of, scan};
use self::held::Held;

pub const CLEAN_LINKS: &str = "clean-links";
pub const DND_IDLE: &str = "dnd-idle";
pub const WHO_REACTED: &str = "who-reacted";

pub const ON_HOLD: &str = "Your messages are on hold until it runs again or you turn it off.";

pub type Tell = Arc<dyn Fn(PluginAsk) + Send + Sync>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub on: bool,
    pub hold: bool,
    pub status_paused: bool,
    pub values: BTreeMap<String, Value>,
}

pub type SavedPlugins = BTreeMap<String, Saved>;

pub fn move_old_settings(mut saved: Value) -> Value {
    let Some(settings) = saved.as_object_mut() else {
        return saved;
    };
    let mut plugins = serde_json::Map::new();
    for (old, id) in [
        ("clean_links", CLEAN_LINKS),
        ("dnd_idle", DND_IDLE),
        ("who_reacted", WHO_REACTED),
    ] {
        if let Some(on) = settings.remove(old) {
            plugins.insert(id.to_owned(), json!({ "on": on, "values": {} }));
        }
    }
    let minutes = settings.remove("idle_minutes");
    let phone = settings.remove("push_while_idle");
    if let Some(values) = plugins
        .get_mut(DND_IDLE)
        .and_then(|idle| idle.get_mut("values"))
    {
        *values = json!({
            "after": minutes.unwrap_or(json!(10)).to_string(),
            "phone": phone.unwrap_or(json!(true)),
        });
    }
    if !plugins.is_empty() {
        settings.insert("plugins".to_owned(), Value::Object(plugins));
    }
    saved
}

pub struct PluginAsk {
    pub id: String,
    run: u64,
    pub ask: Ask,
}

pub struct Entry {
    pub id: String,
    pub plugin: Arc<dyn Plugin>,
    pub stopped: bool,
    pub problem: Option<String>,
    notice: Option<String>,
    outside: Option<Stamp>,
    running: Option<(u64, Values)>,
}

pub struct Broken {
    pub id: String,
    pub problem: String,
    notice: Option<String>,
}

pub struct Changes {
    pub notices: Vec<String>,
    pub outdated: Vec<String>,
}

fn could_not_start(name: &str) -> String {
    format!("The {name} plugin couldn't start. The plugins page in settings shows why.")
}

pub struct Plugins {
    entries: Vec<Entry>,
    broken: Vec<Broken>,
    layers: Layers,
    tell: Tell,
    folder: Option<PathBuf>,
    looked: bool,
    held: BTreeMap<String, String>,
    revision: u64,
    last_run: u64,
    fields: BTreeMap<(String, String), TextEdit>,
}

impl Entry {
    fn new(id: String, plugin: Arc<dyn Plugin>, outside: Option<Stamp>) -> Self {
        Self {
            id,
            plugin,
            stopped: false,
            problem: None,
            notice: None,
            outside,
            running: None,
        }
    }

    pub const fn is_outside(&self) -> bool {
        self.outside.is_some()
    }

    pub fn can_hold(&self) -> bool {
        self.is_outside() && self.plugin.about().reach.contains(&Reach::Outgoing)
    }

    fn stop(&mut self) {
        if self.running.take().is_some() {
            self.plugin.stop();
        }
    }
}

impl Plugins {
    pub fn new(
        built_in: impl IntoIterator<Item = (&'static str, Arc<dyn Plugin>)>,
        folder: Option<PathBuf>,
        tell: Tell,
    ) -> Self {
        let entries = built_in
            .into_iter()
            .map(|(id, plugin)| Entry::new(id.to_owned(), plugin, None))
            .collect();
        Self {
            entries,
            broken: Vec::new(),
            layers: Layers::default(),
            tell,
            folder,
            looked: false,
            held: BTreeMap::new(),
            revision: 0,
            last_run: 0,
            fields: BTreeMap::new(),
        }
    }

    pub fn layers(&self) -> Layers {
        self.layers.clone()
    }

    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn broken(&self) -> &[Broken] {
        &self.broken
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn stamps(&self) -> BTreeMap<String, Stamp> {
        self.entries
            .iter()
            .filter_map(|entry| Some((entry.id.clone(), entry.outside.clone()?)))
            .collect()
    }

    fn running(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|entry| entry.running.is_some())
    }

    fn find(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| entry.id == id)
    }

    pub fn is_idle(&self) -> bool {
        self.running().next().is_none()
    }

    pub fn apply(&mut self, saved: &SavedPlugins) {
        let before: Vec<_> = self.running_ids();
        for index in 0..self.entries.len() {
            self.apply_one(index, saved);
        }
        if self.running_ids() != before || self.to_hold(saved) != self.held {
            self.relayer(saved);
        }
    }

    pub fn holds(&self, id: &str) -> bool {
        self.held.contains_key(id)
    }

    fn to_hold(&self, saved: &SavedPlugins) -> BTreeMap<String, String> {
        if self.folder.is_none() {
            return BTreeMap::new();
        }
        saved
            .iter()
            .filter(|(_, saved)| saved.on && saved.hold)
            .filter_map(|(id, _)| {
                let name = match self.entries.iter().find(|entry| entry.id == *id) {
                    Some(entry) if entry.running.is_some() || !entry.can_hold() => return None,
                    Some(entry) => entry.plugin.about().name.clone(),
                    None if self.looked && self.broken.iter().all(|broken| broken.id != *id) => {
                        return None;
                    }
                    None => folder_of(id).to_owned(),
                };
                Some((id.clone(), name))
            })
            .collect()
    }

    fn running_ids(&self) -> Vec<(String, u64)> {
        self.running()
            .filter_map(|entry| Some((entry.id.clone(), entry.running.as_ref()?.0)))
            .collect()
    }

    pub fn outside_running(&self) -> Vec<(String, u64)> {
        let mut running = self.running_ids();
        running.retain(|(id, _)| id != folder_of(id));
        running
    }

    fn relayer(&mut self, saved: &SavedPlugins) {
        self.revision += 1;
        self.held = self.to_hold(saved);
        let held = self.held.values().cloned().map(Held::layer);
        let running = self
            .running()
            .map(|entry| Arc::clone(&entry.plugin) as Arc<dyn Middleware>);
        self.layers.set(held.chain(running));
    }

    fn apply_one(&mut self, index: usize, saved: &SavedPlugins) {
        let Some(entry) = self.entries.get_mut(index) else {
            return;
        };
        let empty = Saved::default();
        let saved = saved.get(&entry.id).unwrap_or(&empty);
        if !saved.on || (saved.status_paused && entry.plugin.sets_status()) {
            entry.stopped = false;
            entry.problem = None;
            entry.stop();
            return;
        }
        if entry.stopped {
            return;
        }
        let values = entry.plugin.about().values(&saved.values);
        match &mut entry.running {
            Some((_, current)) => {
                if *current != values {
                    entry.plugin.configure(&values);
                    *current = values;
                    self.revision += 1;
                }
            }
            None => {
                self.last_run += 1;
                let (id, run, tell) = (entry.id.clone(), self.last_run, Arc::clone(&self.tell));
                let host = Host::new(move |ask| {
                    tell(PluginAsk {
                        id: id.clone(),
                        run,
                        ask,
                    });
                });
                entry.problem = None;
                entry.running = Some((run, values.clone()));
                entry.plugin.start(host, &values);
            }
        }
    }

    pub fn start_again(&mut self, id: &str, saved: &SavedPlugins) {
        if let Some(entry) = self.find(id) {
            entry.stopped = false;
        }
        self.apply(saved);
    }

    pub fn receive(&mut self, asked: PluginAsk, saved: &SavedPlugins) -> Option<Ask> {
        let entry = self.find(&asked.id)?;
        let current = entry.running.as_ref().map(|(run, _)| *run);
        match asked.ask {
            Ask::RestoreStatus => return Some(Ask::RestoreStatus),
            _ if current != Some(asked.run) => return None,
            Ask::Redraw => self.revision += 1,
            Ask::Failed(problem) => entry.problem = Some(problem),
            Ask::Stopped(why) => {
                let name = entry.plugin.about().name.clone();
                entry.stop();
                entry.stopped = true;
                let (mut notice, problem) = if why.contains('\n') {
                    (could_not_start(&name), why)
                } else {
                    let notice = format!("The {name} plugin stopped: {why}.");
                    (notice, format!("Stopped, because {why}."))
                };
                entry.problem = Some(problem);
                self.relayer(saved);
                if self.holds(&asked.id) {
                    notice = format!("{notice} {ON_HOLD}");
                }
                if let Some(entry) = self.find(&asked.id) {
                    entry.notice = Some(notice.clone());
                }
                return Some(Ask::Notice(notice));
            }
            Ask::Insert(_)
            | Ask::Copy(_)
            | Ask::Notice(_)
            | Ask::SendPresence
            | Ask::LoadReactors { .. } => return Some(asked.ask),
        }
        None
    }

    pub fn found(&mut self, found: Vec<FoundPlugin>, saved: &SavedPlugins) -> Changes {
        self.looked = true;
        let mut notices = Vec::new();
        let mut outdated: Vec<String> = std::mem::take(&mut self.broken)
            .into_iter()
            .filter_map(|broken| broken.notice)
            .collect();
        let before = self.entries.len();
        let mut known: BTreeMap<String, Entry> = BTreeMap::new();
        for entry in self.entries.extract_if(.., |entry| entry.is_outside()) {
            known.insert(entry.id.clone(), entry);
        }
        for FoundPlugin { id, found } in found {
            match found {
                Found::Same => self.entries.extend(known.remove(&id)),
                Found::Read(plugin, stamp) => {
                    self.entries.push(Entry::new(id, plugin, Some(stamp)));
                }
                Found::Broken(problem) => {
                    let on = saved.get(&id).is_some_and(|saved| saved.on);
                    let notice = on.then(|| could_not_start(folder_of(&id)));
                    if let Some(notice) = &notice {
                        match outdated.iter().position(|shown| shown == notice) {
                            Some(shown) => drop(outdated.swap_remove(shown)),
                            None => notices.push(notice.clone()),
                        }
                    }
                    self.broken.push(Broken {
                        id,
                        problem,
                        notice,
                    });
                }
            }
        }
        let gone = !known.is_empty();
        for mut entry in known.into_values() {
            entry.stop();
            outdated.extend(entry.notice);
        }
        if gone || self.entries.len() != before {
            self.relayer(saved);
        }
        self.apply(saved);
        Changes { notices, outdated }
    }

    pub fn quit(&mut self) {
        for entry in &mut self.entries {
            entry.stop();
        }
    }

    pub fn event(&self, event: &ClientEvent) {
        for entry in self.running() {
            entry.plugin.event(event);
        }
    }

    pub fn heard(&self, message: &Message) {
        for entry in self.running() {
            entry.plugin.heard(message);
        }
    }

    pub fn tick(&self, moment: &Moment) -> Option<Duration> {
        self.running()
            .filter_map(|entry| entry.plugin.tick(moment))
            .min()
    }

    pub fn compose(&self, text: &mut String) {
        for entry in self.running() {
            entry.plugin.compose(text);
        }
    }

    pub fn on_screen(
        &self,
        channel: discidium_core::model::ChannelId,
        reacted: &std::collections::BTreeSet<discidium_core::model::MessageId>,
    ) {
        for entry in self.running() {
            entry.plugin.on_screen(channel, reacted);
        }
    }

    pub fn status_options<'a>(
        &'a self,
        saved: &'a SavedPlugins,
    ) -> impl Iterator<Item = &'a Entry> {
        self.entries.iter().filter(|entry| {
            !entry.stopped
                && entry.plugin.sets_status()
                && saved.get(&entry.id).is_some_and(|plugin| plugin.on)
        })
    }

    pub fn status_setter(&self) -> Option<&str> {
        self.running()
            .find(|entry| entry.plugin.sets_status())
            .map(|entry| entry.plugin.about().name.as_str())
    }

    pub fn reaches(&self, reach: &Reach) -> bool {
        self.running()
            .any(|entry| entry.plugin.about().reach.contains(reach))
    }

    pub fn silences_notifications(&self) -> bool {
        self.running()
            .any(|entry| entry.plugin.silences_notifications())
    }

    pub fn draw(&self, slot: &Slot<'_>) -> Vec<(&str, discidium_plugin::Piece)> {
        self.running()
            .filter_map(|entry| Some((entry.id.as_str(), entry.plugin.draw(slot)?)))
            .collect()
    }

    pub fn players(&self) -> impl Iterator<Item = (u64, &dyn discidium_plugin::music::Controller)> {
        self.running()
            .filter_map(|entry| Some((entry.running.as_ref()?.0, entry.plugin.player()?)))
    }

    pub fn press(&self, id: &str, button: &str) {
        if let Some(entry) = self.running().find(|entry| entry.id == id) {
            entry.plugin.press(button);
        }
    }

    pub fn open_fields(&mut self, id: &str, saved: &SavedPlugins) {
        let Some(entry) = self.entries.iter().find(|entry| entry.id == id) else {
            return;
        };
        let about = entry.plugin.about();
        let empty = BTreeMap::new();
        let values = about.values(saved.get(id).map_or(&empty, |saved| &saved.values));
        for setting in &about.settings {
            if matches!(setting.kind, Kind::Text { .. }) {
                self.fields.insert(
                    (id.to_owned(), setting.key.clone()),
                    TextEdit::new(values.text(&setting.key)),
                );
            }
        }
    }

    pub fn field(&self, id: &str, key: &str) -> Option<&TextEdit> {
        self.fields.get(&(id.to_owned(), key.to_owned()))
    }

    pub fn field_mut(&mut self, id: &str, key: &str) -> &mut TextEdit {
        self.fields
            .entry((id.to_owned(), key.to_owned()))
            .or_default()
    }
}

#[cfg(test)]
mod tests;
