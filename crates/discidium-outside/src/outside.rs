use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use discidium_core::http::{Endpoint, Written};
use discidium_core::{Answer, Decision, Middleware};
use discidium_plugin::{About, Ask, Host, Message, Piece, Plugin, Reach, Slot, Values};
use serde_json::value::RawValue;
use tokio::sync::{oneshot, watch};
use tracing::info;

use crate::drawings::{Drawings, SlotName, Wanted, read};
use crate::internet::{Access, Internet};
use crate::manifest::Manifest;
use crate::process::PluginProcess;
use crate::protocol::{Action, Answered, Draft, Fetch, Fetched, Job, Outcome, Uses, raw};

const ANSWER_WITHIN: Duration = Duration::from_secs(10);
const TURNED_OFF: &str = "it was turned off or reloaded before it was done";

pub struct Outside {
    about: About,
    folder: PathBuf,
    process: Arc<PluginProcess>,
    access: Arc<Access>,
    running: Mutex<Option<Running>>,
}

struct Running {
    id: u32,
    shared: Arc<Shared>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Starting,
    Running,
    TurnedOff,
    Failed,
}

pub(crate) struct Shared {
    pub name: String,
    pub folder: PathBuf,
    host: Host,
    reach: Vec<Reach>,
    access: Arc<Access>,
    stage: watch::Sender<Stage>,
    values: Mutex<Values>,
    uses: Mutex<Uses>,
    drawings: Mutex<Drawings>,
    drawing: Mutex<VecDeque<Vec<Wanted>>>,
    answers: Mutex<BTreeMap<u32, oneshot::Sender<Answered>>>,
    last_answer: AtomicU32,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    pub fn values(&self) -> Values {
        lock(&self.values).clone()
    }

    pub fn take_wanted(&self) -> io::Result<Option<Box<RawValue>>> {
        let (forget, wanted) = lock(&self.drawings).take_wanted();
        if wanted.is_empty() {
            return Ok(None);
        }
        let job = raw(&Job::Draw {
            forget,
            wanted: &wanted,
        })?;
        lock(&self.drawing).push_back(wanted);
        Ok(Some(job))
    }

    pub fn stopped(&self, why: &str) {
        self.stage.send_replace(Stage::Failed);
        lock(&self.answers).clear();
        self.host.ask(Ask::Stopped(why.to_owned()));
    }

    pub fn starts_over(&self) {
        self.stage.send_replace(Stage::Starting);
        lock(&self.answers).clear();
        lock(&self.drawing).clear();
        lock(&self.drawings).outdate();
    }

    pub fn did(self: &Arc<Self>, process: &Arc<PluginProcess>, id: u32, outcome: Outcome) {
        for line in outcome.logs {
            info!(plugin = self.name, "{line}");
        }
        if let Some(uses) = outcome.uses {
            if let Err(why) = self.check(&uses) {
                process.stop(id);
                self.stopped(&why);
                return;
            }
            let draws = !uses.slots.is_empty();
            *lock(&self.uses) = uses;
            self.stage.send_replace(Stage::Running);
            if draws {
                self.redraw();
            }
        }
        if let Some(problem) = outcome.problem {
            self.host.ask(Ask::Failed(problem));
        }
        for (answer, answered) in outcome.answers {
            let waiting = lock(&self.answers).remove(&answer);
            if let Some(waiting) = waiting {
                let _ = waiting.send(answered);
            }
        }
        for action in outcome.actions {
            self.act(action);
        }
        for fetch in outcome.fetches {
            self.fetch(process, id, fetch);
        }
        if let Some(drawn) = outcome.drawn {
            self.drew(&drawn);
        }
        if outcome.changed {
            self.redraw();
        }
    }

    fn needs(&self, reach: &Reach, name: &str) -> Result<(), String> {
        if self.reach.contains(reach) {
            return Ok(());
        }
        Err(format!(
            "it needs \"{name}\" in \"reach\" in plugin.json for what it does"
        ))
    }

    fn check(&self, uses: &Uses) -> Result<(), String> {
        if uses.messages || uses.slots.keys().any(|slot| slot.shows_messages()) {
            self.needs(&Reach::Messages, "messages")?;
        }
        if uses.sending {
            self.needs(&Reach::Outgoing, "outgoing")?;
        }
        Ok(())
    }

    fn act(&self, action: Action) {
        let ask = match action {
            Action::Insert(text) => match self.needs(&Reach::Composer, "composer") {
                Ok(()) => Ask::Insert(text),
                Err(why) => Ask::Failed(why),
            },
            Action::Copy(text) => Ask::Copy(text),
            Action::Notice(text) => Ask::Notice(text),
        };
        self.host.ask(ask);
    }

    fn fetch(self: &Arc<Self>, process: &Arc<PluginProcess>, id: u32, fetch: Fetch) {
        let number = fetch.id;
        let back = Arc::clone(process);
        let done = move |fetched: Fetched| {
            back.give(id, &Job::Fetched(number, &fetched));
        };
        if let Err(why) = self.access.fetch(fetch, done) {
            self.host.ask(Ask::Failed(why.clone()));
            process.give(id, &Job::Fetched(number, &Fetched::Failure(why)));
        }
    }

    fn drew(&self, drawn: &[String]) {
        let wanted = lock(&self.drawing).pop_front().unwrap_or_default();
        let mut changed = false;
        for (wanted, drawn) in wanted.iter().zip(drawn) {
            let nodes = read(drawn).unwrap_or_else(|problem| {
                self.host.ask(Ask::Failed(format!(
                    "Something could not be drawn: {problem}"
                )));
                Vec::new()
            });
            changed |= lock(&self.drawings).finish(wanted, nodes);
        }
        if changed {
            self.host.ask(Ask::Redraw);
        }
    }

    fn redraw(&self) {
        lock(&self.drawings).outdate();
        self.host.ask(Ask::Redraw);
    }
}

impl Outside {
    pub fn open(
        folder: &Path,
        process: Arc<PluginProcess>,
        internet: Option<Internet>,
    ) -> Result<Self, String> {
        let Manifest { about, sites } = Manifest::open(folder)?;
        Ok(Self {
            about,
            folder: folder.to_owned(),
            process,
            access: Arc::new(Access::new(internet, &sites)),
            running: Mutex::new(None),
        })
    }

    fn give(&self, job: &Job<'_>) {
        if let Some(running) = lock(&self.running).as_ref() {
            self.process.give(running.id, job);
        }
    }
}

impl Plugin for Outside {
    fn about(&self) -> &About {
        &self.about
    }

    fn start(&self, host: Host, values: &Values) {
        self.stop();
        let shared = Arc::new(Shared {
            name: self.about.name.clone(),
            folder: self.folder.clone(),
            host,
            reach: self.about.reach.clone(),
            access: Arc::clone(&self.access),
            stage: watch::Sender::new(Stage::Starting),
            values: Mutex::new(values.clone()),
            uses: Mutex::default(),
            drawings: Mutex::default(),
            drawing: Mutex::default(),
            answers: Mutex::default(),
            last_answer: AtomicU32::new(0),
        });
        let id = self.process.start(Arc::clone(&shared));
        *lock(&self.running) = Some(Running { id, shared });
    }

    fn stop(&self) {
        let stopped = lock(&self.running).take();
        if let Some(Running { id, shared }) = stopped {
            shared.stage.send_if_modified(|stage| {
                let on = *stage != Stage::Failed;
                if on {
                    *stage = Stage::TurnedOff;
                }
                on
            });
            self.process.stop(id);
            let waiting = std::mem::take(&mut *lock(&shared.answers));
            drop(waiting);
        }
    }

    fn configure(&self, values: &Values) {
        if let Some(running) = lock(&self.running).as_ref() {
            *lock(&running.shared.values) = values.clone();
        }
        self.give(&Job::Configure(values));
    }

    fn heard(&self, message: &Message) {
        let listens = lock(&self.running)
            .as_ref()
            .is_some_and(|running| lock(&running.shared.uses).messages);
        if listens {
            self.give(&Job::Message(message));
        }
    }

    fn draw(&self, slot: &Slot<'_>) -> Option<Piece> {
        let (slot, message) = match slot {
            Slot::MessageText(message) => (SlotName::MessageText, Some(*message)),
            Slot::MessageBelow(message) => (SlotName::MessageBelow, Some(*message)),
            Slot::MessageTools(message) => (SlotName::MessageTools, Some(*message)),
            Slot::ComposerTools => (SlotName::ComposerTools, None),
            Slot::Reaction(_) => return None,
        };
        let (id, shared) = lock(&self.running)
            .as_ref()
            .map(|running| (running.id, Arc::clone(&running.shared)))?;
        let replace = *lock(&shared.uses).slots.get(&slot)?;
        let look = lock(&shared.drawings).look(slot, message);
        if look.asked {
            self.process.draw(id, &shared);
        }
        if look.nodes.is_empty() {
            return None;
        }
        Some(if replace {
            Piece::Replace(look.nodes)
        } else {
            Piece::Add(look.nodes)
        })
    }

    fn press(&self, button: &str) {
        self.give(&Job::Press(button));
    }
}

async fn ask(process: &PluginProcess, id: u32, shared: &Shared, draft: Draft) -> Option<Answered> {
    let mut stage = shared.stage.subscribe();
    let stage = *stage
        .wait_for(|stage| *stage != Stage::Starting)
        .await
        .ok()?;
    if stage != Stage::Running {
        return None;
    }
    if !lock(&shared.uses).sending {
        return Some(Answered::Text(draft.text));
    }
    let number = shared.last_answer.fetch_add(1, Ordering::Relaxed);
    let (sender, answer) = oneshot::channel();
    lock(&shared.answers).insert(number, sender);
    if !process.give(id, &Job::Send(number, &draft)) {
        return None;
    }
    answer.await.ok()
}

impl Middleware for Outside {
    fn name(&self) -> &str {
        &self.about.name
    }

    fn request<'a>(&'a self, endpoint: &'a mut Endpoint) -> Option<Answer<'a>> {
        if !self.about.reach.contains(&Reach::Outgoing) {
            return None;
        }
        let Written {
            channel,
            text,
            edit,
        } = endpoint.written()?;
        let draft = Draft {
            text: text.clone(),
            channel,
            edit,
        };
        let running = lock(&self.running)
            .as_ref()
            .map(|running| (running.id, Arc::clone(&running.shared)));
        Some(Box::pin(async move {
            let Some((id, shared)) = running else {
                return Decision::Drop {
                    why: Some(TURNED_OFF.to_owned()),
                };
            };
            let asked = ask(&self.process, id, &shared, draft);
            let why = match tokio::time::timeout(ANSWER_WITHIN, asked).await {
                Ok(Some(Answered::Text(new))) => {
                    *text = new;
                    return Decision::Continue;
                }
                Ok(Some(Answered::Stop(why) | Answered::Failed(why))) => why,
                _ if *shared.stage.borrow() == Stage::TurnedOff => TURNED_OFF.to_owned(),
                Ok(None) => "it stopped before it was done".to_owned(),
                Err(_late) => "it didn't answer in time".to_owned(),
            };
            Decision::Drop {
                why: (!why.is_empty()).then_some(why),
            }
        }))
    }
}
