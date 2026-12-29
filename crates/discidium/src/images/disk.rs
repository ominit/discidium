use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, SystemTime};

use rune::image::{Image, Lottie};
use tokio::sync::oneshot;

use crate::state::Wake;

const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const MAX_FILES: usize = 16_384;
const FINISH_WITHIN: Duration = Duration::from_secs(1);

pub(super) enum Decode {
    Picture(Image),
    Sticker(Lottie),
}

struct Pending {
    key: String,
    bytes: Arc<[u8]>,
    decode: Decode,
}

impl Pending {
    fn finish(&self, store: &mut Store) -> bool {
        let success = match &self.decode {
            Decode::Picture(image) => image.is_ready().then(|| image.error().is_none()),
            Decode::Sticker(animation) => animation.is_ready().then(|| animation.error().is_none()),
        };
        if success == Some(true)
            && let Err(error) = store.write(&self.key, &self.bytes)
        {
            tracing::debug!(%error, "could not cache image");
        }
        success.is_some()
    }
}

struct Account {
    store: Store,
    pending: Vec<Pending>,
}

enum Job {
    Read(String, oneshot::Sender<Option<Vec<u8>>>),
    Write(Pending),
    Decoded,
    Select(Option<PathBuf>),
    Forget(PathBuf),
    Finish(mpsc::Sender<()>),
}

#[derive(Default)]
pub(super) struct Disk {
    jobs: Arc<OnceLock<mpsc::Sender<Job>>>,
    folder: Option<PathBuf>,
}

impl Disk {
    pub fn waker(&self, redraw: Wake) -> Wake {
        let jobs = Arc::downgrade(&self.jobs);
        Arc::new(move || {
            if let Some(jobs) = jobs.upgrade()
                && let Some(sender) = jobs.get()
            {
                let _ = sender.send(Job::Decoded);
            }
            redraw();
        })
    }

    fn submit(&mut self, job: Job) {
        if self.jobs.get().is_none() {
            let (send, receive) = mpsc::channel();
            if let Err(error) = std::thread::Builder::new()
                .name("image-cache".into())
                .spawn(move || run(receive))
            {
                tracing::warn!(%error, "could not start image cache");
                return;
            }
            let _ = self.jobs.set(send);
        }
        if let Some(jobs) = self.jobs.get() {
            let _ = jobs.send(job);
        }
    }

    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    pub fn select(&mut self, folder: Option<PathBuf>) {
        if folder != self.folder {
            self.submit(Job::Select(folder.clone()));
            self.folder = folder;
        }
    }

    pub fn forget(&mut self, folder: &Path) {
        self.submit(Job::Forget(folder.to_owned()));
    }

    pub fn read(&self, url: &str) -> Option<oneshot::Receiver<Option<Vec<u8>>>> {
        self.folder.as_ref()?;
        let (send, receive) = oneshot::channel();
        self.jobs.get()?.send(Job::Read(key(url), send)).ok()?;
        Some(receive)
    }

    pub fn write(&self, url: &str, bytes: Arc<[u8]>, decode: Decode) {
        if self.folder.is_some()
            && !bytes.is_empty()
            && bytes.len() as u64 <= MAX_FILE
            && let Some(jobs) = self.jobs.get()
        {
            let _ = jobs.send(Job::Write(Pending {
                key: key(url),
                bytes,
                decode,
            }));
        }
    }

    pub fn finish(&self) {
        if !self.finish_within(FINISH_WITHIN) {
            tracing::warn!("quit before the image cache was saved");
        }
    }

    fn finish_within(&self, timeout: Duration) -> bool {
        let Some(jobs) = self.jobs.get() else {
            return true;
        };
        let (send, receive) = mpsc::channel();
        jobs.send(Job::Finish(send)).is_ok() && receive.recv_timeout(timeout).is_ok()
    }
}

fn run(jobs: mpsc::Receiver<Job>) {
    let mut accounts = BTreeMap::<PathBuf, Account>::new();
    let mut active = None;
    let mut finishing = Vec::new();
    for job in jobs {
        match job {
            Job::Select(folder) => {
                if let Some(path) = &folder {
                    accounts.entry(path.clone()).or_insert_with(|| Account {
                        store: Store::new(path.clone()),
                        pending: Vec::new(),
                    });
                }
                active = folder;
            }
            Job::Forget(folder) => {
                accounts.remove(&folder);
                if let Err(error) = fs::remove_dir_all(folder)
                    && error.kind() != io::ErrorKind::NotFound
                {
                    tracing::warn!(%error, "could not remove image cache");
                }
            }
            Job::Read(key, reply) => {
                if !reply.is_closed() {
                    let account = active.as_ref().and_then(|path| accounts.get(path));
                    let _ = reply.send(account.and_then(|account| account.store.read(&key)));
                }
                continue;
            }
            Job::Write(write) => {
                if let Some(account) = active.as_ref().and_then(|path| accounts.get_mut(path))
                    && !write.finish(&mut account.store)
                {
                    account.pending.push(write);
                }
                continue;
            }
            Job::Decoded => {}
            Job::Finish(reply) => finishing.push(reply),
        }
        accounts.retain(|path, account| {
            account
                .pending
                .retain(|write| !write.finish(&mut account.store));
            Some(path) == active.as_ref() || !account.pending.is_empty()
        });
        if accounts.values().all(|account| account.pending.is_empty()) {
            for reply in finishing.drain(..) {
                let _ = reply.send(());
            }
        }
    }
}

fn key(url: &str) -> String {
    let Some((path, query)) = url.split_once('?') else {
        return url.to_owned();
    };
    if ![
        "https://cdn.discordapp.com/attachments/",
        "https://media.discordapp.net/attachments/",
    ]
    .iter()
    .any(|prefix| path.starts_with(prefix))
    {
        return url.to_owned();
    }
    let mut key = path.to_owned();
    for field in query.split('&') {
        if !matches!(field.split_once('='), Some(("ex" | "is" | "hm", _))) {
            key.push(if key.len() == path.len() { '?' } else { '&' });
            key.push_str(field);
        }
    }
    key
}

fn hash(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

struct Store {
    folder: PathBuf,
    index: Option<Index>,
}

impl Store {
    fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            index: None,
        }
    }

    fn path(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{:016x}.image", hash(key)))
    }

    fn read(&self, key: &str) -> Option<Vec<u8>> {
        let path = self.path(key);
        let info = path.symlink_metadata().ok()?;
        if !info.is_file() || info.len() > MAX_FILE + 8 {
            return None;
        }
        let mut bytes = Vec::with_capacity(usize::try_from(info.len()).ok()?);
        fs::File::open(path)
            .ok()?
            .take(MAX_FILE + 9)
            .read_to_end(&mut bytes)
            .ok()?;
        let (content, checksum) = bytes.split_last_chunk::<8>()?;
        if content.is_empty()
            || content.len() as u64 > MAX_FILE
            || hash((key, content)).to_le_bytes() != *checksum
        {
            return None;
        }
        bytes.truncate(content.len());
        Some(bytes)
    }

    fn write(&mut self, key: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.path(key);
        if self.index.is_none() {
            self.index = Some(Index::scan(&self.folder)?);
        }
        let mut file = Vec::with_capacity(bytes.len() + 8);
        file.extend_from_slice(bytes);
        file.extend_from_slice(&hash((key, bytes)).to_le_bytes());
        let size = file.len() as u64;
        if let Some(index) = &mut self.index {
            index.make_room(&path, size, MAX_BYTES, MAX_FILES)?;
            if let Err(error) = crate::private_file::write(&path, file) {
                let _ = fs::remove_file(path.with_extension("partial"));
                self.index = None;
                return Err(error);
            }
            index.add(path, SystemTime::now(), size);
        }
        Ok(())
    }
}

#[derive(Default)]
struct Index {
    files: BTreeSet<(SystemTime, PathBuf, u64)>,
    bytes: u64,
}

impl Index {
    fn scan(folder: &Path) -> io::Result<Self> {
        let mut index = Self::default();
        fs::create_dir_all(folder)?;
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let path = entry.path();
            let info = entry.metadata()?;
            if !info.is_file() {
                continue;
            }
            match path.extension().and_then(|ext| ext.to_str()) {
                Some("image") => {
                    index.add(path, info.modified()?, info.len());
                }
                Some("partial") => fs::remove_file(path)?,
                _ => {}
            }
        }
        Ok(index)
    }

    fn add(&mut self, path: PathBuf, time: SystemTime, size: u64) {
        self.files.insert((time, path, size));
        self.bytes += size;
    }

    fn make_room(&mut self, path: &Path, size: u64, bytes: u64, files: usize) -> io::Result<()> {
        if path.try_exists()?
            && let Some(old) = self.files.iter().find(|(_, file, _)| file == path).cloned()
        {
            self.files.remove(&old);
            self.bytes -= old.2;
        }
        while self.bytes + size > bytes || self.files.len() >= files {
            let Some((_, oldest, size)) = self.files.first() else {
                break;
            };
            if let Err(error) = fs::remove_file(oldest)
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(error);
            }
            self.bytes -= size;
            self.files.pop_first();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
