use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::engine::{self, Compile, Engine};
use crate::ledger::Mark;
use crate::protocol::{Order, Outcome, Report, VERSION, read_line, write};

const WAITING_JOBS: usize = 1024;
const STACK: usize = 4 * 1024 * 1024;
const SHORTEST_SLEEP: Duration = Duration::from_millis(10);
const LONGEST_SLEEP: Duration = Duration::from_hours(24 * 7);

type Output = Arc<Mutex<Box<dyn Write + Send>>>;

struct Running {
    jobs: SyncSender<String>,
    stopped: Arc<AtomicBool>,
}

struct Plugin {
    id: u32,
    folder: PathBuf,
    cache: Option<PathBuf>,
    mark: Arc<Mark>,
    output: Output,
    stopped: Arc<AtomicBool>,
    sleepers: BTreeSet<(Instant, u32)>,
}

pub fn host(
    mut input: impl BufRead,
    output: Box<dyn Write + Send>,
    compile: &Compile,
) -> io::Result<()> {
    let output = Arc::new(Mutex::new(output));
    send(
        &output,
        &Report::Hello {
            version: VERSION.to_owned(),
        },
    );
    let mut running: BTreeMap<u32, Running> = BTreeMap::new();
    let mut line = String::new();
    let mut place = (PathBuf::new(), None);
    let ended = loop {
        match read_line(&mut input, &mut line) {
            Ok(true) => {}
            Ok(false) => break Ok(()),
            Err(error) => break Err(error),
        }
        match serde_json::from_str(&line)? {
            Order::Begin { ledger, cache } => place = (ledger, cache),
            Order::Start {
                plugin: id,
                folder,
                job,
            } => {
                let (jobs, queue) = sync_channel(WAITING_JOBS);
                let stopped = Arc::new(AtomicBool::new(false));
                let plugin = Plugin {
                    id,
                    folder,
                    cache: place.1.clone(),
                    mark: Arc::new(Mark::new(&place.0, id)),
                    output: Arc::clone(&output),
                    stopped: Arc::clone(&stopped),
                    sleepers: BTreeSet::new(),
                };
                let (compile, first) = (Arc::clone(compile), job.get().to_owned());
                let started = std::thread::Builder::new()
                    .name(format!("plugin {id}"))
                    .stack_size(STACK)
                    .spawn(move || plugin.live(&compile, &first, &queue));
                if let Err(error) = started {
                    stopped_because(&output, id, error.to_string());
                }
                running.insert(id, Running { jobs, stopped });
            }
            Order::Give { plugin, job } => {
                if let Some(to) = running.get(&plugin)
                    && matches!(
                        to.jobs.try_send(job.get().to_owned()),
                        Err(TrySendError::Full(_))
                    )
                {
                    to.stopped.store(true, Ordering::Relaxed);
                    running.remove(&plugin);
                    let why = "it was too slow to keep up".to_owned();
                    stopped_because(&output, plugin, why);
                }
            }
            Order::Stop { plugin } => {
                if let Some(stopped) = running.remove(&plugin) {
                    stopped.stopped.store(true, Ordering::Relaxed);
                }
            }
        }
    };
    for plugin in running.into_values() {
        plugin.stopped.store(true, Ordering::Relaxed);
    }
    ended
}

fn send(output: &Output, report: &Report) {
    let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = write(&mut *output, report).and_then(|()| output.flush());
}

fn stopped_because(output: &Output, plugin: u32, why: String) {
    send(output, &Report::Stopped { plugin, why });
}

struct Ending {
    id: u32,
    mark: Arc<Mark>,
    output: Output,
    stopped: Arc<AtomicBool>,
}

impl Drop for Ending {
    fn drop(&mut self) {
        self.mark.set(false);
        if std::thread::panicking() && !self.stopped.load(Ordering::Relaxed) {
            stopped_because(&self.output, self.id, "it crashed".to_owned());
        }
    }
}

impl Plugin {
    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    fn live(mut self, compile: &Compile, first: &str, queue: &Receiver<String>) {
        let _ending = Ending {
            id: self.id,
            mark: Arc::clone(&self.mark),
            output: Arc::clone(&self.output),
            stopped: Arc::clone(&self.stopped),
        };
        self.mark.set(true);
        let stopped = Arc::clone(&self.stopped);
        match engine::open(&self.folder, self.cache.as_deref(), compile, stopped) {
            Ok(mut engine) => {
                let ended = self
                    .give(engine.as_mut(), first)
                    .and_then(|()| self.serve(engine.as_mut(), queue));
                if let Err(why) = ended {
                    self.explain(&why);
                }
            }
            Err(why) => self.explain(&why),
        }
    }

    fn explain(&self, why: &str) {
        if !self.stopped.swap(true, Ordering::Relaxed) {
            stopped_because(&self.output, self.id, why.to_owned());
        }
    }

    fn give(&mut self, engine: &mut dyn Engine, job: &str) -> Result<(), String> {
        #[derive(Deserialize)]
        struct Done(Vec<(u32, f64)>, Outcome);

        let done = engine.give(job)?;
        let Done(sleeps, outcome) = serde_json::from_str(&done)
            .map_err(|error| format!("it answered with something unreadable: {error}"))?;
        for (id, wait) in sleeps {
            let wait = Duration::try_from_secs_f64(wait / 1000.0)
                .unwrap_or_default()
                .clamp(SHORTEST_SLEEP, LONGEST_SLEEP);
            self.sleepers.insert((Instant::now() + wait, id));
        }
        if !self.is_stopped() {
            let plugin = self.id;
            send(&self.output, &Report::Did { plugin, outcome });
        }
        Ok(())
    }

    fn serve(&mut self, engine: &mut dyn Engine, queue: &Receiver<String>) -> Result<(), String> {
        loop {
            let job = match queue.try_recv() {
                Ok(job) => Ok(job),
                Err(_empty) => {
                    self.mark.set(false);
                    let job = match self.sleepers.first() {
                        Some((at, _)) => {
                            queue.recv_timeout(at.saturating_duration_since(Instant::now()))
                        }
                        None => queue.recv().map_err(RecvTimeoutError::from),
                    };
                    self.mark.set(true);
                    job
                }
            };
            if self.is_stopped() {
                return Ok(());
            }
            match job {
                Ok(job) => self.give(engine, &job)?,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            let now = Instant::now();
            while let Some(sleeper) = self.sleepers.first().copied()
                && sleeper.0 <= now
            {
                self.sleepers.remove(&sleeper);
                self.give(engine, &format!("{{\"timer\":{}}}", sleeper.1))?;
            }
        }
    }
}
