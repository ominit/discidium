#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Track<'a> {
    pub source: &'a str,
    pub title: &'a str,
    pub artist: Option<&'a str>,
    pub url: Option<&'a str>,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Play,
    Pause,
    Next,
    Previous,
    Seek(u64),
    Shuffle(bool),
    Repeat(Repeat),
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Controls {
    pub playing: Option<bool>,
    pub previous: bool,
    pub next: bool,
    pub seek: bool,
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
}

impl Controls {
    pub fn allows(self, command: Command, track: Track<'_>) -> bool {
        match command {
            Command::Play => self.playing == Some(false),
            Command::Pause => self.playing == Some(true),
            Command::Next => self.next,
            Command::Previous => self.previous,
            Command::Seek(ms) => self.seek && track.duration_ms.is_some_and(|end| ms < end),
            Command::Shuffle(on) => self.shuffle == Some(!on),
            Command::Repeat(mode) => self.repeat.is_some_and(|current| current != mode),
        }
    }
}

pub trait Controller {
    fn controls(&self, track: Track<'_>) -> Option<Controls>;
    fn send(&self, track: Track<'_>, command: Command);
}
