use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use discidium_core::model::{ChannelId, ForumTag, Id, MessageId, StickerItem, UserId};
use discidium_core::{FileSource, OutgoingFile, ReplyTo, VoiceClip};
use rune::TextEdit;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::emoji::Choice;
use crate::private_file;
use crate::state::Draft;

const LIST: &str = "unsent.json";
const FINISH_WITHIN: Duration = Duration::from_secs(5);

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Place {
    Disk(OsString),
    Kept(String),
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFile {
    pub name: String,
    pub size: Option<u64>,
    place: Place,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedAttachment {
    pub original: String,
    pub spoiler: bool,
    pub file: SavedFile,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedText {
    text: String,
    pills: Vec<(usize, usize, String)>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedBox {
    pub text: SavedText,
    pub files: Vec<SavedAttachment>,
    pub draft: Draft,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPost {
    pub title: SavedText,
    pub body: SavedText,
    pub tags: Vec<Id<ForumTag>>,
    pub files: Vec<SavedAttachment>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPoll {
    pub question: SavedText,
    pub answers: Vec<(SavedText, Option<Choice>)>,
    pub hours: u32,
    pub several: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedMessage {
    pub channel: ChannelId,
    pub content: String,
    pub stickers: Vec<StickerItem>,
    pub files: Vec<SavedFile>,
    pub voice: Option<VoiceClip>,
    pub reply_to: Option<ReplyTo>,
    pub error: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedRecording {
    pub channel: ChannelId,
    pub levels: Vec<u8>,
    pub clip: VoiceClip,
    pub file: SavedFile,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub boxes: BTreeMap<ChannelId, SavedBox>,
    pub posts: BTreeMap<ChannelId, SavedPost>,
    pub polls: BTreeMap<ChannelId, SavedPoll>,
    pub messages: BTreeMap<MessageId, SavedMessage>,
    pub recording: Option<SavedRecording>,
}

pub struct Kept {
    name: String,
    bytes: Arc<[u8]>,
}

fn name_of(id: u64) -> String {
    format!("{id:016x}")
}

impl Kept {
    pub fn of(source: &FileSource) -> Option<Self> {
        match source {
            FileSource::Memory { id, bytes } => Some(Self {
                name: name_of(*id),
                bytes: Arc::clone(bytes),
            }),
            FileSource::Disk(_) => None,
        }
    }
}

impl SavedFile {
    pub fn new(name: &str, size: Option<u64>, source: &FileSource, folder: &Path) -> Self {
        let place = match source {
            FileSource::Memory { id, .. } => Place::Kept(name_of(*id)),
            FileSource::Disk(path) => path
                .strip_prefix(folder)
                .ok()
                .and_then(Path::to_str)
                .map_or_else(
                    || Place::Disk(path.clone().into_os_string()),
                    |kept| Place::Kept(kept.to_owned()),
                ),
        };
        Self {
            name: name.to_owned(),
            size,
            place,
        }
    }

    pub fn of(file: &OutgoingFile, folder: &Path) -> Self {
        Self::new(&file.name, file.size, &file.source, folder)
    }

    fn path(&self, folder: &Path) -> PathBuf {
        match &self.place {
            Place::Disk(path) => path.into(),
            Place::Kept(name) => folder.join(name),
        }
    }

    pub fn open(self, folder: &Path) -> OutgoingFile {
        OutgoingFile {
            source: FileSource::Disk(self.path(folder)),
            name: self.name,
            size: self.size,
        }
    }

    fn is_there(&mut self, folder: &Path) -> bool {
        match std::fs::metadata(self.path(folder)) {
            Ok(details) => {
                self.size = Some(details.len());
                true
            }
            Err(error) => error.kind() != ErrorKind::NotFound,
        }
    }

    fn kept(&self) -> Option<&str> {
        match &self.place {
            Place::Kept(name) => Some(name),
            Place::Disk(_) => None,
        }
    }
}

impl SavedText {
    pub fn of(edit: &TextEdit) -> Self {
        let pills = edit.pills();
        Self {
            text: edit.text.clone(),
            pills: pills
                .map(|(range, tag)| (range.start, range.end, tag.to_owned()))
                .collect(),
        }
    }

    fn is_written(&self) -> bool {
        !self.text.trim().is_empty()
    }

    pub fn put_before(self, edit: &mut TextEdit) {
        edit.set_caret(0);
        if !edit.text.is_empty() {
            edit.insert("\n");
            edit.set_caret(0);
        }
        edit.insert(&self.text);
        for (start, end, tag) in self.pills.into_iter().rev() {
            if let Some(label) = self.text.get(start..end) {
                edit.replace_with_pill(start..end, tag, label);
            }
        }
        edit.set_caret(edit.text.len());
    }

    pub fn open(self) -> TextEdit {
        let mut edit = TextEdit::new("");
        self.put_before(&mut edit);
        edit
    }
}

impl SavedBox {
    pub fn is_written(&self) -> bool {
        self.text.is_written() || !self.files.is_empty()
    }
}

impl SavedPost {
    pub fn is_written(&self) -> bool {
        self.title.is_written() || self.body.is_written() || !self.files.is_empty()
    }
}

impl SavedPoll {
    pub fn is_written(&self) -> bool {
        let mut answers = self.answers.iter();
        self.question.is_written()
            || answers.any(|(text, emoji)| text.is_written() || emoji.is_some())
    }
}

impl SavedMessage {
    fn is_written(&self) -> bool {
        !self.content.is_empty() || !self.stickers.is_empty() || !self.files.is_empty()
    }
}

impl Saved {
    fn is_empty(&self) -> bool {
        self.boxes.is_empty()
            && self.posts.is_empty()
            && self.polls.is_empty()
            && self.messages.is_empty()
            && self.recording.is_none()
    }

    pub fn staged(&self) -> impl Iterator<Item = &SavedAttachment> {
        let boxes = self.boxes.values().flat_map(|unsent| &unsent.files);
        boxes.chain(self.posts.values().flat_map(|post| &post.files))
    }

    fn files(&self) -> impl Iterator<Item = &SavedFile> {
        let sent = self.messages.values().flat_map(|message| &message.files);
        let recorded = self.recording.iter().map(|recording| &recording.file);
        self.staged()
            .map(|staged| &staged.file)
            .chain(sent)
            .chain(recorded)
    }

    fn forget_missing(&mut self, folder: &Path) {
        let boxes = self.boxes.values_mut().map(|unsent| &mut unsent.files);
        let posts = self.posts.values_mut().map(|post| &mut post.files);
        for files in boxes.chain(posts) {
            files.retain_mut(|staged| staged.file.is_there(folder));
        }
        for message in self.messages.values_mut() {
            message.files.retain_mut(|file| file.is_there(folder));
        }
        self.boxes.retain(|_, unsent| unsent.is_written());
        self.posts.retain(|_, post| post.is_written());
        self.messages.retain(|_, message| message.is_written());
        self.recording
            .take_if(|recording| !recording.file.is_there(folder));
    }
}

type Loaded = Box<dyn FnOnce(Saved) + Send>;

enum Job {
    Save(PathBuf, Box<Saved>, Vec<Kept>),
    Load(PathBuf, Loaded),
    Forget(PathBuf),
    Finish(Sender<()>),
}

#[derive(Clone)]
pub struct Store {
    folder: PathBuf,
    jobs: Sender<Job>,
}

impl Store {
    pub fn open(folder: PathBuf) -> Self {
        let (jobs, waiting) = channel();
        std::thread::spawn(move || work(&waiting));
        Self { folder, jobs }
    }

    pub fn folder(&self, account: UserId) -> PathBuf {
        self.folder.join(account.to_string())
    }

    fn ask(&self, job: Job) {
        if self.jobs.send(job).is_err() {
            warn!("the writer of unsent messages stopped");
        }
    }

    pub fn save(&self, account: UserId, saved: Saved, kept: Vec<Kept>) {
        self.ask(Job::Save(self.folder(account), Box::new(saved), kept));
    }

    pub fn load(&self, account: UserId, loaded: Loaded) {
        self.ask(Job::Load(self.folder(account), loaded));
    }

    pub fn forget(&self, account: UserId) {
        self.ask(Job::Forget(self.folder(account)));
    }

    pub fn finish(&self) {
        let (done, finished) = channel();
        self.ask(Job::Finish(done));
        if finished.recv_timeout(FINISH_WITHIN).is_err() {
            warn!("quit before the unsent messages were saved");
        }
    }
}

fn work(waiting: &Receiver<Job>) {
    while let Ok(job) = waiting.recv() {
        let done = match job {
            Job::Save(folder, saved, kept) => save(&folder, &saved, &kept),
            Job::Forget(folder) => remove(&folder),
            Job::Load(folder, loaded) => {
                loaded(load(&folder));
                Ok(())
            }
            Job::Finish(done) => {
                let _ = done.send(());
                Ok(())
            }
        };
        if let Err(error) = done {
            warn!(%error, "could not save the unsent messages");
        }
    }
}

fn remove(folder: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        Ok(()) | Err(_) => Ok(()),
    }
}

fn save(folder: &Path, saved: &Saved, kept: &[Kept]) -> std::io::Result<()> {
    if saved.is_empty() {
        return remove(folder);
    }
    for Kept { name, bytes } in kept {
        let path = folder.join(name);
        if !path.exists()
            && let Err(error) = private_file::write(&path, bytes)
        {
            warn!(%error, "could not keep an unsent file");
        }
    }
    let list = serde_json::to_vec(saved).map_err(std::io::Error::other)?;
    private_file::write(&folder.join(LIST), list)?;
    let needed: Vec<&str> = saved.files().filter_map(SavedFile::kept).collect();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        if name != LIST && !needed.iter().any(|needed| name == **needed) {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn load(folder: &Path) -> Saved {
    let list = match std::fs::read(folder.join(LIST)) {
        Ok(list) => list,
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                warn!(%error, "could not read the unsent messages");
            }
            return Saved::default();
        }
    };
    let mut saved: Saved = serde_json::from_slice(&list).unwrap_or_else(|error| {
        let (line, column) = (error.line(), error.column());
        warn!(line, column, "ignoring unreadable unsent messages");
        Saved::default()
    });
    saved.forget_missing(folder);
    saved
}

#[cfg(test)]
mod tests;
