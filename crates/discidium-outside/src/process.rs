use std::collections::BTreeMap;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::value::RawValue;
use tracing::{debug, warn};

use crate::launch::{Launch, Link};
use crate::ledger::Ledger;
use crate::outside::Shared;
use crate::protocol::{Job, Order, Outcome, Report, VERSION, raw, read_line, write};

const CRASHES: usize = 3;
const CRASHES_WITHIN: Duration = Duration::from_mins(1);

pub struct PluginProcess {
    launch: Launch,
    cache: Option<PathBuf>,
    desk: Mutex<Desk>,
}

#[derive(Default)]
struct Desk {
    plugins: BTreeMap<u32, Arc<Shared>>,
    last: u32,
    running: Option<Running>,
    launches: u64,
    crashes: Vec<Instant>,
    closed: bool,
}

struct Running {
    launch: u64,
    orders: Sender<Next>,
    ledger: Arc<Ledger>,
    process: Arc<Mutex<Option<Child>>>,
    writer: JoinHandle<()>,
}

enum Next {
    Start(u32, Arc<Shared>),
    Give(u32, Box<RawValue>),
    Draw(u32, Arc<Shared>),
    Stop(u32),
}

impl PluginProcess {
    pub fn new(launch: Launch, cache: Option<PathBuf>) -> Arc<Self> {
        Arc::new(Self {
            launch,
            cache,
            desk: Mutex::default(),
        })
    }

    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_running(&self) -> bool {
        self.desk().running.is_some()
    }

    pub(crate) fn start(self: &Arc<Self>, shared: Arc<Shared>) -> u32 {
        let mut desk = self.desk();
        desk.last += 1;
        let id = desk.last;
        desk.plugins.insert(id, Arc::clone(&shared));
        self.order(&mut desk, Next::Start(id, shared));
        drop(desk);
        id
    }

    pub(crate) fn stop(&self, id: u32) {
        let mut desk = self.desk();
        desk.plugins.remove(&id);
        if desk.plugins.is_empty() {
            desk.running = None;
        } else if let Some(running) = &desk.running {
            let _ = running.orders.send(Next::Stop(id));
        }
        drop(desk);
    }

    pub(crate) fn give(&self, id: u32, job: &Job<'_>) -> bool {
        let Ok(job) = raw(job) else {
            return false;
        };
        self.tell(Next::Give(id, job))
    }

    pub(crate) fn draw(&self, id: u32, shared: &Arc<Shared>) {
        self.tell(Next::Draw(id, Arc::clone(shared)));
    }

    fn tell(&self, next: Next) -> bool {
        self.desk()
            .running
            .as_ref()
            .is_some_and(|running| running.orders.send(next).is_ok())
    }

    pub fn close(&self) {
        let running = {
            let mut desk = self.desk();
            desk.closed = true;
            desk.plugins.clear();
            desk.running.take()
        };
        if let Some(running) = running {
            drop(running.orders);
            kill(&running.process);
            let _ = running.writer.join();
            kill(&running.process);
        }
    }

    fn order(self: &Arc<Self>, desk: &mut Desk, next: Next) {
        if desk.closed {
            return;
        }
        if desk.running.is_none()
            && let Err(error) = self.launch(desk)
        {
            desk.stop_all(&format!("Discidium couldn't run it: {error}"));
            return;
        }
        if let Some(running) = &desk.running {
            let _ = running.orders.send(next);
        }
    }

    fn launch(self: &Arc<Self>, desk: &mut Desk) -> io::Result<()> {
        desk.launches += 1;
        let launch = desk.launches;
        let ledger = Arc::new(Ledger::new()?);
        let (orders, waiting) = channel();
        let process = Arc::new(Mutex::new(None));
        let (desk_of, held, marks) = (Arc::clone(self), Arc::clone(&process), Arc::clone(&ledger));
        let writer = std::thread::Builder::new()
            .name("plugin orders".to_owned())
            .spawn(move || desk_of.drive(launch, &waiting, &held, &marks))?;
        desk.running = Some(Running {
            launch,
            orders,
            ledger,
            process,
            writer,
        });
        Ok(())
    }

    fn drive(
        self: &Arc<Self>,
        launch: u64,
        waiting: &Receiver<Next>,
        held: &Arc<Mutex<Option<Child>>>,
        ledger: &Ledger,
    ) {
        let Link {
            input,
            output,
            process,
        } = match (self.launch)() {
            Ok(link) => link,
            Err(error) => {
                let mut desk = self.desk();
                if desk.is_on(launch) {
                    desk.running = None;
                    desk.stop_all(&format!("Discidium couldn't run it: {error}"));
                }
                drop(desk);
                return;
            }
        };
        *lock(held) = process;
        let listener = Arc::clone(self);
        let listening = std::thread::Builder::new()
            .name("plugin reports".to_owned())
            .spawn(move || listener.listen(launch, output));
        if let Err(error) = listening {
            warn!(%error, "could not listen to the plugin process");
        }
        if let Err(error) = self.write(input, waiting, ledger.path()) {
            debug!(%error, "the plugin process stopped listening");
            return;
        }
        let process = lock(held).take();
        if let Some(mut process) = process {
            let _ = process.kill();
            let _ = process.wait();
        }
    }

    fn write(
        &self,
        input: Box<dyn Write + Send>,
        waiting: &Receiver<Next>,
        ledger: &Path,
    ) -> io::Result<()> {
        let mut input = BufWriter::new(input);
        let begin = Order::Begin {
            ledger: ledger.to_owned(),
            cache: self.cache.clone(),
        };
        write(&mut input, &begin)?;
        loop {
            let next = match waiting.try_recv() {
                Ok(next) => next,
                Err(TryRecvError::Disconnected) => return input.flush(),
                Err(TryRecvError::Empty) => {
                    input.flush()?;
                    let Ok(next) = waiting.recv() else {
                        return Ok(());
                    };
                    next
                }
            };
            match next {
                Next::Start(plugin, shared) => {
                    let values = shared.values();
                    let order = Order::Start {
                        plugin,
                        folder: shared.folder.clone(),
                        job: &raw(&Job::Start(&values))?,
                    };
                    write(&mut input, &order)?;
                }
                Next::Give(plugin, job) => {
                    write(&mut input, &Order::Give { plugin, job: &job })?;
                }
                Next::Draw(plugin, shared) => {
                    if let Some(job) = shared.take_wanted()? {
                        write(&mut input, &Order::Give { plugin, job: &job })?;
                    }
                }
                Next::Stop(plugin) => write(&mut input, &Order::Stop { plugin })?,
            }
        }
    }

    fn listen(self: &Arc<Self>, launch: u64, output: Box<dyn Read + Send>) {
        let mut output = BufReader::new(output);
        let mut line = String::new();
        while matches!(read_line(&mut output, &mut line), Ok(true)) {
            let Ok(report) = serde_json::from_str(&line) else {
                warn!("the plugin process said something unreadable");
                break;
            };
            match report {
                Report::Hello { version } if version != VERSION => {
                    let mut desk = self.desk();
                    if desk.is_on(launch) {
                        desk.running = None;
                        desk.stop_all("Discidium was updated. Restart it to use plugins");
                    }
                    drop(desk);
                    return;
                }
                Report::Hello { .. } => {}
                Report::Did { plugin, outcome } => self.did(launch, plugin, outcome),
                Report::Stopped { plugin, why } => {
                    if let Some(shared) = self.plugin(launch, plugin) {
                        shared.stopped(&why);
                    }
                }
            }
        }
        self.died(launch);
    }

    fn plugin(&self, launch: u64, plugin: u32) -> Option<Arc<Shared>> {
        let desk = self.desk();
        desk.plugins
            .get(&plugin)
            .filter(|_| desk.is_on(launch))
            .map(Arc::clone)
    }

    fn did(self: &Arc<Self>, launch: u64, plugin: u32, outcome: Outcome) {
        if let Some(shared) = self.plugin(launch, plugin) {
            shared.did(self, plugin, outcome);
        }
    }

    fn died(self: &Arc<Self>, launch: u64) {
        let mut desk = self.desk();
        if !desk.is_on(launch) {
            return;
        }
        let Some(running) = desk.running.take() else {
            return;
        };
        kill(&running.process);
        let busy = running.ledger.busy();
        drop(running);
        warn!(?busy, "the plugin process stopped");
        for id in &busy {
            if let Some(shared) = desk.plugins.remove(id) {
                shared.stopped("it crashed");
            }
        }
        if busy.is_empty() {
            desk.crashes.push(Instant::now());
            desk.crashes.retain(|at| at.elapsed() < CRASHES_WITHIN);
        }
        if desk.crashes.len() >= CRASHES {
            desk.crashes.clear();
            desk.stop_all("the process that runs plugins keeps crashing");
            return;
        }
        let others: Vec<_> = desk
            .plugins
            .iter()
            .map(|(id, shared)| (*id, Arc::clone(shared)))
            .collect();
        for (id, shared) in others {
            shared.starts_over();
            self.order(&mut desk, Next::Start(id, shared));
        }
        drop(desk);
    }
}

impl Desk {
    fn is_on(&self, launch: u64) -> bool {
        self.running
            .as_ref()
            .is_some_and(|running| running.launch == launch)
    }

    fn stop_all(&mut self, why: &str) {
        for shared in std::mem::take(&mut self.plugins).into_values() {
            shared.stopped(why);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn kill(process: &Mutex<Option<Child>>) {
    let process = lock(process).take();
    if let Some(mut process) = process {
        let _ = process.kill();
        let _ = process.wait();
    }
}
