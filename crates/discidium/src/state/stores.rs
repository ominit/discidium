use super::*;

pub(super) struct Stores {
    pub calls: RefCell<rejoin::Calls>,
    pub conversations: RefCell<conversations::Saved>,
    pub emoji_uses: RefCell<emoji_uses::Saved>,
    pub last_places: RefCell<last_place::Saved>,
    pub unsent: Option<UnsentStore>,
    pub offline: Option<offline::Store>,
    staged_files: Cell<u64>,
}

impl Stores {
    pub fn open(backend: &Backend) -> Self {
        let path = |name: &str| backend.data_dir.as_ref().map(|dir| dir.join(name));
        Self {
            calls: RefCell::new(rejoin::Calls::load(backend.data_dir.as_deref())),
            conversations: RefCell::new(conversations::Saved::load(path("bot-conversations.json"))),
            emoji_uses: RefCell::new(emoji_uses::Saved::load(path("emoji-uses.json"))),
            last_places: RefCell::new(last_place::Saved::load(path("last-place.json"))),
            unsent: path("unsent").map(UnsentStore::open),
            offline: path("cache").map(offline::Store::open),
            staged_files: Cell::default(),
        }
    }

    pub fn reserve_files(&self, count: u64) -> u64 {
        let previous = self.staged_files.get();
        self.staged_files.set(previous + count);
        previous + 1
    }
}
