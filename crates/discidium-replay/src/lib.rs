mod fake;
mod record;
mod voice;

pub use fake::{FakeDiscord, ReceivedRequest};
pub use record::{Entry, LoadError, Recorder, Recording, redact};
pub use voice::card::Card;
pub use voice::h264::Encoder as CardEncoder;
pub use voice::{FakeCamera, FakeVoice, Trouble, VideoCodec};
