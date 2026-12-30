use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use discidium_core::model::UserId;
use rune::ScrollAnchor;

use super::*;
use crate::private_file;

const CHECKPOINT: Duration = Duration::from_secs(30);
const FINISH_WITHIN: Duration = Duration::from_secs(5);
const HISTORY: &str = "history.json";
const READING: &str = "reading.json";

#[derive(Default, Serialize, Deserialize)]
struct Positions {
    reading: BTreeMap<ChannelId, Vec<(String, f64)>>,
    channels: BTreeMap<GuildId, ChannelId>,
    folders: BTreeSet<i64>,
}

impl Positions {
    fn of(client: &ClientScreen) -> Self {
        Self {
            reading: client
                .reading
                .iter()
                .map(|(id, anchors)| {
                    (
                        *id,
                        anchors
                            .iter()
                            .map(|anchor| (anchor.key.clone(), anchor.local_offset))
                            .collect(),
                    )
                })
                .collect(),
            channels: client.last_channels.clone(),
            folders: client.open_folders.clone(),
        }
    }

    fn restore(self, client: &mut ClientScreen) {
        client.reading = self
            .reading
            .into_iter()
            .map(|(id, anchors)| {
                (
                    id,
                    anchors
                        .into_iter()
                        .map(|(key, offset)| ScrollAnchor::new(key, offset))
                        .collect(),
                )
            })
            .collect();
        client.last_channels = self.channels;
        client.open_folders = self.folders;
    }
}

pub struct Saved {
    pub(super) cache: Cache,
    positions: Positions,
}

fn read(folder: &Path, id: UserId, kind: AccountKind) -> Option<Saved> {
    let bytes = std::fs::read(folder.join(HISTORY)).ok()?;
    let cache = Cache::from_offline(&bytes, id)?;
    if cache.me()?.bot != (kind == AccountKind::Bot) {
        return None;
    }
    let positions = std::fs::read(folder.join(READING))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    Some(Saved { cache, positions })
}

pub(super) type Warm = Receiver<Box<Saved>>;

struct Save {
    id: UserId,
    source: discidium_core::CacheReader,
    live: bool,
    positions: Option<Positions>,
    warm: Option<Sender<Box<Saved>>>,
}

enum Job {
    Load(UserId, AccountKind, Sender<Inbox>, Wake),
    Save(Save),
    Forget(UserId),
    Finish(Sender<()>),
}

#[derive(Clone)]
pub(super) struct Store {
    root: PathBuf,
    jobs: Sender<Job>,
}

impl Store {
    pub(super) fn open(root: PathBuf) -> Self {
        let (jobs, work) = channel();
        let path = root.clone();
        std::thread::spawn(move || writer(&path, &work));
        Self { root, jobs }
    }

    fn images(&self, id: UserId) -> PathBuf {
        self.root.join(id.to_string()).join("images")
    }

    pub(super) fn park(&self, client: &ClientScreen) -> Warm {
        let (send, receive) = channel();
        self.save(client, true, Some(send));
        receive
    }

    fn save(&self, client: &ClientScreen, closing: bool, warm: Option<Sender<Box<Saved>>>) {
        if client.source == AccountSource::Waiting || client.session.credentials_rejected() {
            return;
        }
        let Some(id) = client.session.cache().me().map(|me| me.id) else {
            return;
        };
        let _ = self.jobs.send(Job::Save(Save {
            id,
            source: client.session.cache_reader(),
            live: client.source == AccountSource::Live,
            positions: closing.then(|| Positions::of(client)),
            warm,
        }));
    }

    pub(super) fn finish(&self) {
        let (done, finished) = channel();
        if self.jobs.send(Job::Finish(done)).is_err()
            || finished.recv_timeout(FINISH_WITHIN).is_err()
        {
            warn!("quit before the offline cache was saved");
        }
    }
}

fn writer(root: &Path, work: &Receiver<Job>) {
    let folder = |id: UserId| root.join(id.to_string());
    let mut written = HashMap::new();
    while let Ok(job) = work.recv() {
        match job {
            Job::Load(id, kind, inbox, wake) => {
                let saved = read(&folder(id), id, kind).map(Box::new);
                if inbox.send(Inbox::Cached { id, saved }).is_ok() {
                    wake();
                }
            }
            Job::Save(Save {
                id,
                source,
                live,
                positions,
                warm,
            }) => {
                let path = folder(id);
                if let Some(positions) = &positions {
                    let result = serde_json::to_vec(positions)
                        .map_err(std::io::Error::other)
                        .and_then(|data| private_file::write(&path.join(READING), data));
                    if let Err(error) = result {
                        warn!(%error, "could not save reading positions");
                    }
                }
                let cache = source.read();
                let key = (source.session, cache.offline_revision());
                let write = live && written.get(&id) != Some(&key);
                if (!write && warm.is_none()) || cache.me().is_none_or(|me| me.id != id) {
                    continue;
                }
                let Some(snapshot) = cache.offline_snapshot() else {
                    continue;
                };
                drop(cache);
                drop(source);
                if write {
                    let result = snapshot
                        .encode()
                        .map_err(std::io::Error::other)
                        .and_then(|data| private_file::write(&path.join(HISTORY), data));
                    match result {
                        Ok(()) => {
                            written.insert(id, key);
                        }
                        Err(error) => warn!(%error, "could not cache conversations"),
                    }
                }
                if let (Some(send), Some(positions)) = (warm, positions)
                    && let Some(cache) = Cache::from_snapshot(snapshot, id)
                {
                    let _ = send.send(Box::new(Saved { cache, positions }));
                }
            }
            Job::Forget(id) => {
                written.remove(&id);
                let path = folder(id);
                for name in [HISTORY, READING] {
                    let file = path.join(name);
                    for path in [&file, &file.with_extension("partial")] {
                        if let Err(error) = std::fs::remove_file(path)
                            && error.kind() != std::io::ErrorKind::NotFound
                        {
                            warn!(%error, "could not erase cached conversations");
                        }
                    }
                }
            }
            Job::Finish(done) => {
                let _ = done.send(());
            }
        }
    }
}

impl State {
    pub(super) fn start_saved(&mut self, account: Parked, slot: Option<usize>) {
        let warm = account.warm();
        let loading = warm.is_none() && self.read_saved(&account);
        if let Some(index) = slot
            && let Some(current) = self.set_current_aside().or_else(|| self.opening.take())
        {
            self.windows.parked_mut().insert(index, current);
        }
        if loading {
            self.opening = Some(account);
            self.track_accounts();
            self.screen = Screen::Starting;
        } else {
            self.start_loaded(account, false, warm);
        }
    }

    fn read_saved(&self, account: &Parked) -> bool {
        let (Some(store), Some(id)) = (&self.stores.offline, account.user_id()) else {
            return false;
        };
        store
            .jobs
            .send(Job::Load(
                id,
                account.saved.account.kind,
                self.inbox_tx.clone(),
                Arc::clone(&self.backend.wake),
            ))
            .is_ok()
    }

    pub(super) fn cached(&mut self, id: UserId, saved: Option<Box<Saved>>) {
        if let Some(account) = self
            .opening
            .take_if(|account| account.user_id() == Some(id))
        {
            self.start_loaded(account, false, saved);
        }
    }

    pub(super) fn show_saved(&mut self, id: SessionId) {
        self.cache_images();
        self.images.set_online(false);
        let arrival = self.arrival(id);
        if let Some(client) = self.client_mut() {
            client.pick_up(arrival);
            if client.name.is_none() {
                client.learn_face();
            }
            client.refresh();
        }
        self.load_unsent(id);
    }

    pub(super) fn cache_images(&mut self) {
        let folder = self.stores.offline.as_ref().and_then(|store| {
            self.client()?
                .session
                .cache()
                .me()
                .map(|me| store.images(me.id))
        });
        self.images.set_cache(folder);
    }

    pub(super) fn forget_cached(&mut self, id: UserId) {
        if let Some(store) = &self.stores.offline {
            self.images.forget_cache(&store.images(id));
            let _ = store.jobs.send(Job::Forget(id));
        }
    }

    pub(super) fn save_cached(&self) {
        if let Some(store) = &self.stores.offline {
            for client in self.everyone() {
                store.save(client, true, None);
            }
        }
    }

    pub(super) fn checkpoint(&mut self, tx: &mut Tx) {
        let Some(store) = self.stores.offline.as_ref() else {
            return;
        };
        let now = Instant::now();
        if now >= self.next_save {
            for client in self.everyone() {
                if client.connection == ConnectionState::Connected {
                    store.save(client, false, None);
                }
            }
            self.next_save = now + CHECKPOINT;
        }
        tx.wake_after(self.next_save.saturating_duration_since(now));
    }
}

impl Saved {
    pub(super) fn take_cache(&mut self) -> Cache {
        std::mem::take(&mut self.cache)
    }

    pub(super) fn restore(self, client: &mut ClientScreen) {
        self.positions.restore(client);
    }
}

impl ClientScreen {
    pub fn using_saved_account(&self) -> bool {
        matches!(
            self.source,
            AccountSource::Provisional | AccountSource::Saved
        )
    }

    pub fn online(&self) -> bool {
        self.connection == ConnectionState::Connected
    }
}

impl State {
    pub(super) fn can_submit(&mut self) -> bool {
        let Some(client) = self.client_mut() else {
            return false;
        };
        if client.online() {
            return true;
        }
        client.notice = Some("You're offline. Try again when you're connected.".to_owned());
        false
    }
}
